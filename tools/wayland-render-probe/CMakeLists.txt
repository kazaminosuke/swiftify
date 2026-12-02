# SPDX-License-Identifier: GPL-3.0-or-later

cmake_minimum_required(VERSION 3.21)
project(swiftify_render_probe LANGUAGES CXX)

find_package(Qt6 6.8 REQUIRED COMPONENTS Quick)
qt_standard_project_setup()

set(trace_dir "${CMAKE_CURRENT_LIST_DIR}/../../src/render")
qt_add_executable(swiftify-render-probe main.cpp "${trace_dir}/WindowRenderTrace.cpp")
qt_add_resources(swiftify-render-probe probe_scene PREFIX / FILES Probe.qml)
target_compile_features(swiftify-render-probe PRIVATE cxx_std_17)
target_include_directories(swiftify-render-probe PRIVATE "${trace_dir}")
target_link_libraries(swiftify-render-probe PRIVATE Qt6::Quick)
