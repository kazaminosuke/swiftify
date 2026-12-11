// SPDX-License-Identifier: GPL-3.0-or-later

//! Hears what is sung in a song, music and all: for every 20 ms, how likely
//! each letter is to be what is being sung, and whether anything is.
//!
//! The model is mrfakename's w2v-bert-2.0-music-lyrics-ctc (MIT), a 24-layer
//! Conformer, run with the ggml that llama.cpp comes with. Its weights are
//! read from the data file of an ONNX conversion, halved to 16 bits, where
//! they follow one another with nothing between; `Layout` has their order.
//! What little that file leaves out (data/ear.bin) is the scale and bias of
//! the first normalization, and the weights that tell if anything is sung.

use std::{
    ffi::{c_int, c_void},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    ptr::{NonNull, null, null_mut},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
};

use llama_cpp_sys_2 as sys;

use crate::{
    cards::{self, Device},
    scores::{LETTERS, Scores},
    sound::{self, BANDS},
};

const WIDTH: i64 = 1_024;
const WIDE: i64 = 4_096;
const LAYERS: usize = 24;
const HEADS: i64 = 16;
const HEAD: i64 = WIDTH / HEADS;
/// frames a convolution sees, up to its own
const KERNEL: i64 = 31;
/// how far back and ahead it tells one distance from another
const BEHIND: i64 = 64;
const AHEAD: i64 = 8;
const EPSILON: f32 = 1e-5;
/// bands heard at once: those of two steps of 10 ms
const INPUT: i64 = 2 * BANDS as i64;

/// frames of 20 ms heard at a time
const WINDOW: usize = 1_000;
/// as many of those at either end are only for the sake of the rest
const CONTEXT: usize = 100;
/// the fewest it can make anything of
const FEWEST: usize = 50;

const WEIGHTS: u64 = 1_162_871_602;
/// what a graphics card needs free for the weights, and to work in
const ROOM: usize = 2_200 << 20;

/// `data/ear.bin`, as numbers
fn remainder() -> Vec<f32> {
    include_bytes!("../data/ear.bin")
        .as_chunks()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect()
}

type Tensor = *mut sys::ggml_tensor;

struct Context(NonNull<sys::ggml_context>);

impl Context {
    /// one that only describes tensors, `tensors` of them and a graph
    fn new(tensors: usize, graph: usize) -> Result<Self, String> {
        // SAFETY: plain functions of their arguments; ggml owns the memory
        let context = unsafe {
            sys::ggml_init(sys::ggml_init_params {
                mem_size: tensors * sys::ggml_tensor_overhead()
                    + if graph > 0 {
                        sys::ggml_graph_overhead_custom(graph, false)
                    } else {
                        0
                    },
                mem_buffer: null_mut(),
                no_alloc: true,
            })
        };
        NonNull::new(context)
            .map(Self)
            .ok_or_else(|| "model: no memory".to_owned())
    }

    fn get(&self) -> *mut sys::ggml_context {
        self.0.as_ptr()
    }

    fn tensor(&self, kind: sys::ggml_type, shape: &[i64]) -> Tensor {
        // SAFETY: the context is alive, and the shape is as long as it says
        unsafe { sys::ggml_new_tensor(self.get(), kind, shape.len() as c_int, shape.as_ptr()) }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: made by ggml_init, freed once
        unsafe { sys::ggml_free(self.get()) }
    }
}

struct Backend(sys::ggml_backend_t);

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: made by ggml, freed once, after all that was made with it
        unsafe { sys::ggml_backend_free(self.0) }
    }
}

struct Buffer(sys::ggml_backend_buffer_t);

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: made by ggml, freed once
        unsafe { sys::ggml_backend_buffer_free(self.0) }
    }
}

struct Allocator(sys::ggml_gallocr_t);

impl Drop for Allocator {
    fn drop(&mut self) {
        // SAFETY: made by ggml, freed once
        unsafe { sys::ggml_gallocr_free(self.0) }
    }
}

/// a tensor of weights, and where in the file it comes from
struct Weight {
    tensor: Tensor,
    offset: u64,
    /// numbers in a row as it is worked with, and rows
    row: usize,
    rows: usize,
    /// the file has the columns where this has the rows
    turned: bool,
    kind: sys::ggml_type,
}

/// takes the weights as they come in the file
struct Layout<'a> {
    context: &'a Context,
    at: u64,
    weights: Vec<Weight>,
}

impl Layout<'_> {
    fn take(
        &mut self,
        kind: sys::ggml_type,
        shape: &[i64],
        row: i64,
        rows: i64,
        turned: bool,
    ) -> Tensor {
        let tensor = self.context.tensor(kind, shape);
        self.weights.push(Weight {
            tensor,
            offset: self.at,
            row: row as usize,
            rows: rows as usize,
            turned,
            kind,
        });
        self.at += 2 * (row * rows) as u64;
        tensor
    }

    /// numbers that are added or multiplied one by one
    fn plain(&mut self, length: i64) -> Tensor {
        self.take(sys::GGML_TYPE_F32, &[length], length, 1, false)
    }

    fn matrix(&mut self, kind: sys::ggml_type, from: i64, to: i64, turned: bool) -> Tensor {
        self.take(kind, &[from, to], from, to, turned)
    }

    fn norm(&mut self) -> Norm {
        Norm(self.plain(WIDTH), self.plain(WIDTH))
    }
}

#[derive(Clone, Copy)]
struct Norm(Tensor, Tensor);

#[derive(Clone, Copy)]
struct Linear {
    weight: Tensor,
    bias: Tensor,
}

struct Feed {
    norm: Norm,
    up: Linear,
    down: Linear,
}

struct Layer {
    before: Feed,
    attend: Norm,
    query: Linear,
    key: Linear,
    value: Linear,
    out: Linear,
    distances: Tensor,
    convolve: Norm,
    gate: Tensor,
    kernel: Tensor,
    between: Norm,
    point: Tensor,
    after: Feed,
    last: Norm,
}

/// the operations, with what they are made in
struct Graph<'a>(&'a Context);

// SAFETY of all these: the context is alive, has been given room for more
// tensors than are made in it, and every tensor is of it or of the weights'
impl Graph<'_> {
    fn add(&self, a: Tensor, b: Tensor) -> Tensor {
        unsafe { sys::ggml_add(self.0.get(), a, b) }
    }

    fn mul(&self, a: Tensor, b: Tensor) -> Tensor {
        unsafe { sys::ggml_mul(self.0.get(), a, b) }
    }

    fn scale(&self, a: Tensor, by: f32) -> Tensor {
        unsafe { sys::ggml_scale(self.0.get(), a, by) }
    }

    fn matrix(&self, weight: Tensor, x: Tensor) -> Tensor {
        unsafe { sys::ggml_mul_mat(self.0.get(), weight, x) }
    }

    fn linear(&self, x: Tensor, by: Linear) -> Tensor {
        self.add(self.matrix(by.weight, x), by.bias)
    }

    fn norm(&self, x: Tensor, by: Norm) -> Tensor {
        let even = unsafe { sys::ggml_norm(self.0.get(), x, EPSILON) };
        self.add(self.mul(even, by.0), by.1)
    }

    fn swish(&self, x: Tensor) -> Tensor {
        unsafe { sys::ggml_silu(self.0.get(), x) }
    }

    fn sigmoid(&self, x: Tensor) -> Tensor {
        unsafe { sys::ggml_sigmoid(self.0.get(), x) }
    }

    fn permute(&self, x: Tensor, axes: [c_int; 4]) -> Tensor {
        let [a, b, c, d] = axes;
        unsafe { sys::ggml_permute(self.0.get(), x, a, b, c, d) }
    }

    fn solid(&self, x: Tensor) -> Tensor {
        unsafe { sys::ggml_cont(self.0.get(), x) }
    }

    fn solid_2d(&self, x: Tensor, shape: [i64; 2]) -> Tensor {
        unsafe { sys::ggml_cont_2d(self.0.get(), x, shape[0], shape[1]) }
    }

    fn turn(&self, x: Tensor) -> Tensor {
        self.solid(unsafe { sys::ggml_transpose(self.0.get(), x) })
    }

    fn reshape(&self, x: Tensor, shape: [i64; 3]) -> Tensor {
        unsafe { sys::ggml_reshape_3d(self.0.get(), x, shape[0], shape[1], shape[2]) }
    }

    /// `step` and `layer` from one row and one layer to the next, and `from`
    /// where to begin, in numbers of 32 bits
    fn view(&self, x: Tensor, shape: [i64; 3], step: i64, layer: i64, from: i64) -> Tensor {
        let bytes = |count: i64| count as usize * size_of::<f32>();
        unsafe {
            sys::ggml_view_3d(
                self.0.get(),
                x,
                shape[0],
                shape[1],
                shape[2],
                bytes(step),
                bytes(layer),
                bytes(from),
            )
        }
    }

    fn feed(&self, x: Tensor, by: &Feed) -> Tensor {
        let wide = self.swish(self.linear(self.norm(x, by.norm), by.up));
        self.add(x, self.scale(self.linear(wide, by.down), 0.5))
    }

    /// attention, in which how far apart two frames are counts too
    /// as `every` has them told apart
    fn attend(&self, x: Tensor, by: &Layer, every: Tensor, frames: i64) -> Tensor {
        let even = self.norm(x, by.attend);
        let split = |by: Linear| self.reshape(self.linear(even, by), [HEAD, HEADS, frames]);
        let query = self.solid(self.permute(split(by.query), [0, 2, 1, 3]));
        let key = self.permute(split(by.key), [0, 2, 1, 3]);
        let value = self.solid(self.permute(split(by.value), [1, 2, 0, 3]));

        // how much each frame cares for each distance from it. frame l cares
        // for frame r by column r - l + frames - 1, so each row is read one
        // column earlier than the one before
        let columns = 2 * frames - 1;
        let distances = unsafe { sys::ggml_get_rows(self.0.get(), by.distances, every) };
        let distance = self.view(
            self.matrix(distances, query),
            [frames, frames, HEADS],
            columns - 1,
            columns * frames,
            frames - 1,
        );

        let care = self.add(self.matrix(key, query), distance);
        let care = self.scale(care, 1.0 / (HEAD as f32).sqrt());
        let care = unsafe { sys::ggml_soft_max(self.0.get(), care) };
        let found = self.permute(self.matrix(value, care), [0, 2, 1, 3]);
        let found = self.solid_2d(found, [WIDTH, frames]);
        self.add(x, self.linear(found, by.out))
    }

    fn convolve(&self, x: Tensor, by: &Layer, frames: i64) -> Tensor {
        let both = self.matrix(by.gate, self.norm(x, by.convolve));
        let half = |from: i64| {
            self.view(
                both,
                [WIDTH, frames, 1],
                2 * WIDTH,
                2 * WIDTH * frames,
                from,
            )
        };
        let open = self.sigmoid(self.solid(half(WIDTH)));
        let gated = self.turn(self.mul(self.solid(half(0)), open));
        let pad = KERNEL - 1;
        // it is padded at both ends, where the model pads the first: what
        // that makes at the last is left
        let heard = unsafe {
            let each = sys::ggml_reshape_4d(self.0.get(), gated, frames, 1, WIDTH, 1);
            sys::ggml_conv_2d_dw_direct(self.0.get(), by.kernel, each, 1, 1, pad as c_int, 0, 1, 1)
        };
        let heard = self.view(
            heard,
            [frames, WIDTH, 1],
            frames + pad,
            (frames + pad) * WIDTH,
            0,
        );
        let heard = self.swish(self.norm(self.turn(heard), by.between));
        self.add(x, self.matrix(by.point, heard))
    }

    fn layer(&self, x: Tensor, by: &Layer, every: Tensor, frames: i64) -> Tensor {
        let x = self.feed(x, &by.before);
        let x = self.attend(x, by, every, frames);
        let x = self.convolve(x, by, frames);
        let x = self.feed(x, &by.after);
        self.norm(x, by.last)
    }
}

// each is freed after those above it that were made with it
pub struct Ear {
    layers: Vec<Layer>,
    norm: Norm,
    project: Linear,
    letters: Linear,
    voice: Linear,
    _weights: Buffer,
    _context: Context,
    backend: Backend,
    pub card: Option<String>,
    path: PathBuf,
    device: Device,
}

impl Ear {
    pub fn is(&self, path: &Path, device: Device) -> bool {
        self.path == path && self.device == device
    }

    pub fn load(path: &Path, device: Device, threads: usize) -> Result<Self, String> {
        let card = cards::place(device, ROOM)?;
        match Self::load_on(path, device, card.as_ref(), threads) {
            // a card that is busier than it said
            Err(_) if card.is_some() && device == Device::Auto => {
                Self::load_on(path, device, None, threads)
            }
            loaded => loaded,
        }
    }

    fn load_on(
        path: &Path,
        device: Device,
        card: Option<&cards::Card>,
        threads: usize,
    ) -> Result<Self, String> {
        cards::hush();
        let length = path
            .metadata()
            .map_err(|error| format!("model: {error}"))?
            .len();
        if length != WEIGHTS {
            return Err("model: not the one expected".into());
        }
        // SAFETY: the card's place came from ggml's own list
        let backend = unsafe {
            match card {
                Some(card) => {
                    sys::ggml_backend_dev_init(sys::ggml_backend_dev_get(card.index), null())
                }
                None => sys::ggml_backend_cpu_init(),
            }
        };
        if backend.is_null() {
            return Err("model: nothing to run it on".into());
        }
        let backend = Backend(backend);
        // what each is quickest with, to the same times
        let kind = match card {
            Some(_) => sys::GGML_TYPE_F16,
            None => sys::GGML_TYPE_Q8_0,
        };

        let context = Context::new(LAYERS * 40 + 16, 0)?;
        let mut file = Layout {
            context: &context,
            at: 0,
            weights: Vec::new(),
        };
        // everything but the matrices first
        let bias = file.plain(WIDTH);
        let none = null_mut();
        let half = |bias| Linear { weight: none, bias };
        let mut layers: Vec<Layer> = (0..LAYERS)
            .map(|_| {
                let before = Feed {
                    norm: file.norm(),
                    up: half(file.plain(WIDE)),
                    down: half(file.plain(WIDTH)),
                };
                let attend = file.norm();
                let [query, key, value, out] = [(); 4].map(|()| half(file.plain(WIDTH)));
                let distances = file.matrix(sys::GGML_TYPE_F32, HEAD, BEHIND + 1 + AHEAD, false);
                let convolve = file.norm();
                let gate = file.matrix(sys::GGML_TYPE_F16, WIDTH, 2 * WIDTH, false);
                let kernel = file.take(
                    sys::GGML_TYPE_F32,
                    &[KERNEL, 1, 1, WIDTH],
                    KERNEL,
                    WIDTH,
                    false,
                );
                let between = file.norm();
                let point = file.matrix(sys::GGML_TYPE_F16, WIDTH, WIDTH, false);
                let after = Feed {
                    norm: file.norm(),
                    up: half(file.plain(WIDE)),
                    down: half(file.plain(WIDTH)),
                };
                Layer {
                    before,
                    attend,
                    query,
                    key,
                    value,
                    out,
                    distances,
                    convolve,
                    gate,
                    kernel,
                    between,
                    point,
                    after,
                    last: file.norm(),
                }
            })
            .collect();
        let letters = file.plain(LETTERS as i64);
        let project = Linear {
            weight: file.matrix(sys::GGML_TYPE_F16, INPUT, WIDTH, true),
            bias,
        };
        for layer in &mut layers {
            layer.before.up.weight = file.matrix(kind, WIDTH, WIDE, true);
            layer.before.down.weight = file.matrix(kind, WIDE, WIDTH, true);
            for part in [
                &mut layer.query,
                &mut layer.key,
                &mut layer.value,
                &mut layer.out,
            ] {
                part.weight = file.matrix(kind, WIDTH, WIDTH, true);
            }
            layer.after.up.weight = file.matrix(kind, WIDTH, WIDE, true);
            layer.after.down.weight = file.matrix(kind, WIDE, WIDTH, true);
        }
        let letters = Linear {
            weight: file.matrix(sys::GGML_TYPE_F16, WIDTH, LETTERS as i64, true),
            bias: letters,
        };
        if file.at != WEIGHTS {
            return Err("model: not the one expected".into());
        }
        let weights = file.weights;
        let plain = |shape: &[i64]| context.tensor(sys::GGML_TYPE_F32, shape);
        let norm = Norm(plain(&[INPUT]), plain(&[INPUT]));
        let voice = Linear {
            weight: plain(&[WIDTH, 1]),
            bias: plain(&[1]),
        };

        // SAFETY: the tensors are the context's, and the backend is alive
        let buffer = unsafe { sys::ggml_backend_alloc_ctx_tensors(context.get(), backend.0) };
        if buffer.is_null() {
            return Err("model: no memory".into());
        }
        let buffer = Buffer(buffer);
        // SAFETY: the buffer is alive
        unsafe {
            sys::ggml_backend_buffer_set_usage(buffer.0, sys::GGML_BACKEND_BUFFER_USAGE_WEIGHTS);
        }
        fill(path, &weights, threads)?;
        let mut rest = &remainder()[..];
        for tensor in [norm.0, norm.1, voice.weight, voice.bias] {
            // SAFETY: as many bytes as the tensor has
            unsafe {
                let length = sys::ggml_nbytes(tensor);
                let (these, others) = rest.split_at(length / size_of::<f32>());
                sys::ggml_backend_tensor_set(tensor, these.as_ptr().cast(), 0, length);
                rest = others;
            }
        }
        if card.is_none() {
            // SAFETY: a processor backend
            unsafe { sys::ggml_backend_cpu_set_n_threads(backend.0, threads as c_int) }
        }
        Ok(Self {
            layers,
            norm,
            project,
            letters,
            voice,
            _weights: buffer,
            _context: context,
            backend,
            card: card.map(|card| card.name.clone()),
            path: path.to_owned(),
            device,
        })
    }

    /// what is sung in the song, which is as long as `sound::RATE` says
    pub fn hear(&self, pcm: &[i16], mut progress: impl FnMut(f32)) -> Result<Scores, String> {
        let bands = sound::features(pcm);
        // two steps of 10 ms to a frame
        let total = bands.len() / BANDS / 2;
        if total < FEWEST {
            return Err("too-short".into());
        }
        let frames = total.min(WINDOW);

        let context = Context::new(LAYERS * 120 + 64, 4_096)?;
        let graph = Graph(&context);
        let input = context.tensor(sys::GGML_TYPE_F32, &[INPUT, frames as i64]);
        // each distance there can be, as the ones told apart
        let far = frames as i64 - 1;
        let told: Vec<i32> = (-far..=far)
            .map(|distance| (distance.clamp(-BEHIND, AHEAD) + BEHIND) as i32)
            .collect();
        let every = context.tensor(sys::GGML_TYPE_I32, &[told.len() as i64]);
        let mut x = graph.linear(graph.norm(input, self.norm), self.project);
        for layer in &self.layers {
            x = graph.layer(x, layer, every, frames as i64);
        }
        let voice = graph.linear(x, self.voice);
        let letters = graph.linear(x, self.letters);
        // SAFETY: the context has room for the graph, and all that is in it
        // is alive until the end of this function
        let (plan, allocator) = unsafe {
            for tensor in [voice, letters] {
                sys::ggml_set_output(tensor);
            }
            for tensor in [input, every] {
                sys::ggml_set_input(tensor);
            }
            let plan = sys::ggml_new_graph_custom(context.get(), 4_096, false);
            sys::ggml_build_forward_expand(plan, voice);
            sys::ggml_build_forward_expand(plan, letters);
            let allocator =
                sys::ggml_gallocr_new(sys::ggml_backend_get_default_buffer_type(self.backend.0));
            (plan, Allocator(allocator))
        };
        // SAFETY: both are alive
        if allocator.0.is_null() || !unsafe { sys::ggml_gallocr_alloc_graph(allocator.0, plan) } {
            return Err("model: no memory".into());
        }

        let mut scores = Scores::new(total);
        let mut heard = vec![0f32; frames * LETTERS];
        let mut sung = vec![0f32; frames];
        let mut done = 0;
        while done < total {
            let from = done.saturating_sub(CONTEXT).min(total - frames);
            let until = if from + frames == total {
                total
            } else {
                from + frames - CONTEXT
            };
            let mut clip = bands[from * 2 * BANDS..(from + frames) * 2 * BANDS].to_vec();
            sound::even(&mut clip);
            // SAFETY: each is as many bytes as its tensor has
            unsafe {
                // an input's memory may have been used since for the rest
                for (tensor, from, length) in [
                    (
                        input,
                        clip.as_ptr().cast::<c_void>(),
                        size_of_val(&clip[..]),
                    ),
                    (every, told.as_ptr().cast(), size_of_val(&told[..])),
                ] {
                    sys::ggml_backend_tensor_set(tensor, from, 0, length);
                }
                if sys::ggml_backend_graph_compute(self.backend.0, plan) != sys::GGML_STATUS_SUCCESS
                {
                    return Err("model: could not be run".into());
                }
                for (tensor, values) in [(letters, &mut heard), (voice, &mut sung)] {
                    let length = size_of_val(&values[..]);
                    sys::ggml_backend_tensor_get(tensor, values.as_mut_ptr().cast(), 0, length);
                }
            }
            let these = done - from..until - from;
            scores.add(
                &heard[these.start * LETTERS..these.end * LETTERS],
                &sung[these],
            );
            done = until;
            progress(done as f32 / total as f32);
        }
        scores.finish()
    }
}

/// reads the weights into their tensors
fn fill(path: &Path, weights: &[Weight], threads: usize) -> Result<(), String> {
    // the workers are told of each by its shape: the tensors stay here
    let shapes: Vec<(u64, usize, usize, bool, sys::ggml_type)> = weights
        .iter()
        .map(|each| (each.offset, each.row, each.rows, each.turned, each.kind))
        .collect();
    let next = AtomicUsize::new(0);
    let (give, take) = mpsc::sync_channel::<Result<(usize, Vec<u8>), String>>(4);
    std::thread::scope(|scope| {
        for _ in 0..threads.clamp(1, 8) {
            let (give, next, shapes) = (give.clone(), &next, &shapes);
            scope.spawn(move || {
                let mut file = match File::open(path) {
                    Ok(file) => file,
                    Err(error) => {
                        let _ = give.send(Err(format!("model: {error}")));
                        return;
                    }
                };
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(offset, row, rows, turned, kind)) = shapes.get(index) else {
                        return;
                    };
                    let read = read(&mut file, offset, row, rows, turned, kind)
                        .map(|bytes| (index, bytes))
                        .map_err(|error| format!("model: {error}"));
                    if give.send(read).is_err() {
                        return;
                    }
                }
            });
        }
        drop(give);
        for read in take {
            let (index, bytes) = read?;
            let tensor = weights[index].tensor;
            // SAFETY: the tensor has been given memory, and as much as this
            unsafe {
                if sys::ggml_nbytes(tensor) != bytes.len() {
                    return Err("model: not the one expected".to_owned());
                }
                sys::ggml_backend_tensor_set(tensor, bytes.as_ptr().cast(), 0, bytes.len());
            }
        }
        Ok(())
    })
}

fn read(
    file: &mut File,
    offset: u64,
    row: usize,
    rows: usize,
    turned: bool,
    kind: sys::ggml_type,
) -> std::io::Result<Vec<u8>> {
    let mut bytes = vec![0u8; 2 * row * rows];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut bytes)?;
    let pairs = bytes.as_chunks::<2>().0;
    let mut halves = vec![0u16; pairs.len()];
    if turned {
        // a block at a time, as both are walked through
        const BLOCK: usize = 32;
        for down in (0..row).step_by(BLOCK) {
            for across in (0..rows).step_by(BLOCK) {
                for i in down..(down + BLOCK).min(row) {
                    for j in across..(across + BLOCK).min(rows) {
                        halves[j * row + i] = u16::from_le_bytes(pairs[i * rows + j]);
                    }
                }
            }
        }
    } else {
        for (to, from) in halves.iter_mut().zip(pairs) {
            *to = u16::from_le_bytes(*from);
        }
    }
    if kind == sys::GGML_TYPE_F16 {
        return Ok(halves.iter().flat_map(|half| half.to_ne_bytes()).collect());
    }
    let mut full = vec![0f32; halves.len()];
    // SAFETY: both are as long as it is told
    unsafe { sys::ggml_fp16_to_fp32_row(halves.as_ptr(), full.as_mut_ptr(), full.len() as i64) };
    if kind == sys::GGML_TYPE_F32 {
        return Ok(full.iter().flat_map(|value| value.to_ne_bytes()).collect());
    }
    // SAFETY: the rows are whole blocks of the kind, and there is room for as
    // many bytes as ggml says they make
    let mut packed = unsafe { vec![0u8; sys::ggml_row_size(kind, row as i64) * rows] };
    unsafe {
        sys::ggml_quantize_chunk(
            kind,
            full.as_ptr(),
            packed.as_mut_ptr().cast(),
            0,
            rows as i64,
            row as i64,
            null(),
        );
    }
    Ok(packed)
}
