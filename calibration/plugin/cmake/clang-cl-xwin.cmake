# Cross-compile MSVC-ABI Windows binaries on Linux: clang-cl + lld-link, with
# the MSVC CRT and Windows SDK unpacked by `xwin splat` (brief §12).
set(CMAKE_SYSTEM_NAME Windows)
set(CMAKE_SYSTEM_PROCESSOR AMD64)

set(XWIN_DIR "$ENV{HOME}/.cache/xwin/splat" CACHE PATH "xwin splat output")

set(CMAKE_C_COMPILER clang-cl)
set(CMAKE_CXX_COMPILER clang-cl)
set(CMAKE_LINKER lld-link)
set(CMAKE_AR llvm-lib)
set(CMAKE_RC_COMPILER llvm-rc)
set(CMAKE_MT llvm-mt)
set(CMAKE_C_COMPILER_TARGET x86_64-pc-windows-msvc)
set(CMAKE_CXX_COMPILER_TARGET x86_64-pc-windows-msvc)

set(_inc
  "/imsvc${XWIN_DIR}/crt/include"
  "/imsvc${XWIN_DIR}/sdk/include/ucrt"
  "/imsvc${XWIN_DIR}/sdk/include/um"
  "/imsvc${XWIN_DIR}/sdk/include/shared"
  "/imsvc${XWIN_DIR}/sdk/include/winrt")
string(JOIN " " _inc_flags ${_inc})
set(CMAKE_C_FLAGS_INIT "${_inc_flags}")
set(CMAKE_CXX_FLAGS_INIT "${_inc_flags} /EHsc")

set(_lib
  "/libpath:${XWIN_DIR}/crt/lib/x86_64"
  "/libpath:${XWIN_DIR}/sdk/lib/um/x86_64"
  "/libpath:${XWIN_DIR}/sdk/lib/ucrt/x86_64")
string(JOIN " " _lib_flags ${_lib})
set(CMAKE_EXE_LINKER_FLAGS_INIT "${_lib_flags}")
set(CMAKE_SHARED_LINKER_FLAGS_INIT "${_lib_flags}")
set(CMAKE_MODULE_LINKER_FLAGS_INIT "${_lib_flags}")

set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)

# xwin splats only the release CRT; CMake's compiler check would link a Debug
# test exe against msvcrtd.lib. Check by compiling a static lib instead.
set(CMAKE_TRY_COMPILE_TARGET_TYPE STATIC_LIBRARY)
