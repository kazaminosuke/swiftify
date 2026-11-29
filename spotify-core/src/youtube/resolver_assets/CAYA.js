// SPDX-License-Identifier: MIT
// Copyright (c) 2021 LuanRT
// Copyright (c) 2026 Caya8205
// Adapted from caya8205-2/innertube-rs src/utils/decipher.rs.

globalThis.window = globalThis;
globalThis.self = globalThis;
globalThis.global = globalThis;
globalThis.document = {
    createElement() { return {}; },
    getElementById() { return null; },
    getElementsByTagName() { return []; },
    querySelector() { return null; },
    querySelectorAll() { return []; },
    addEventListener() {}, removeEventListener() {},
    documentElement: {}, body: {},
    currentScript: { src: "https://www.youtube.com/s/player/base.js" },
};
globalThis.navigator = {
    userAgent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/127.0.0.0 Safari/537.36",
    platform: "Win32",
};
globalThis.location = {
    href: "https://www.youtube.com", protocol: "https:",
    host: "www.youtube.com", hostname: "www.youtube.com", pathname: "/",
};
globalThis.screen = { width: 1920, height: 1080 };
globalThis.history = {};
globalThis.XMLHttpRequest = function () {
    return { open() {}, send() {}, setRequestHeader() {}, addEventListener() {} };
};
globalThis.fetch = async function () {
    return { ok: true, async json() { return {}; }, async text() { return ""; } };
};
globalThis.CustomEvent = function () {};
globalThis.Event = function () {};
globalThis.MessageChannel = function () { return { port1: {}, port2: {} }; };
globalThis.Intl = {
    DateTimeFormat: Object.assign(function () { return { format() { return ""; } }; }, {
        supportedLocalesOf: (locales) => locales || ["en"],
    }),
    NumberFormat: Object.assign(function () { return { format() { return ""; } }; }, {
        supportedLocalesOf: (locales) => locales || ["en"],
    }),
    Collator: Object.assign(function () { return { compare() { return 0; } }; }, {
        supportedLocalesOf: (locales) => locales || ["en"],
    }),
    Segmenter: Object.assign(function () { return { segment() { return []; } }; }, {
        supportedLocalesOf: (locales) => locales || ["en"],
    }),
};

function __swiftify_caya_solve(n, signatureParameter, signature) {
    const synthetic = "https://ytjs.googlevideo.com/videoplayback?expire=1234567890&n=" + encodeURIComponent(n);
    const url = globalThis.__swiftify_player_transform(synthetic, signatureParameter, signature);
    for (const key of Object.getOwnPropertyNames(Object.getPrototypeOf(url))) {
        if (["constructor", "clone", "set", "get"].includes(key)) continue;
        if (typeof url[key] === "function") {
            try { url[key](); } catch (_) {}
        }
    }
    const solvedSignature = signature ? url.get(signatureParameter) : null;
    const solvedN = n ? url.get("n") : null;
    return {
        signature: solvedSignature ? decodeURIComponent(solvedSignature) : null,
        n: solvedN ? decodeURIComponent(solvedN) : null,
    };
}
