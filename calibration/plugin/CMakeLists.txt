cmake_minimum_required(VERSION 3.20)
project(RLCal CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
# BakkesMod and its plugins use the dynamic CRT (/MD).
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreadedDLL")

set(BAKKESMOD_SDK "$ENV{HOME}/.cache/bakkesmodsdk" CACHE PATH "BakkesModSDK checkout (cloned by build.sh)")

add_library(RLCal SHARED src/RLCal.cpp src/Reflect.cpp)
target_include_directories(RLCal PRIVATE "${BAKKESMOD_SDK}/include")
target_link_libraries(RLCal PRIVATE "${BAKKESMOD_SDK}/lib/pluginsdk.lib")
target_compile_definitions(RLCal PRIVATE WIN32_LEAN_AND_MEAN NOMINMAX _CRT_SECURE_NO_WARNINGS)
# The SDK headers are MSVC-flavoured; keep clang quiet about them.
target_compile_options(RLCal PRIVATE /W3 -Wno-microsoft -Wno-pragma-pack -Wno-ignored-pragmas -Wno-unused-private-field
  # SDK #includes differ in case from its filenames; clang-cl resolves them anyway.
  -Wno-nonportable-include-path -Wno-reorder-ctor -Wno-unused-variable)
