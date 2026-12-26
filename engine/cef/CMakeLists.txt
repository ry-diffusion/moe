# Ours, not the archive's: no script from the download is run. Only its C++ sources are compiled.
cmake_minimum_required(VERSION 3.21)
project(cefwrap CXX)
file(GLOB_RECURSE SRC libcef_dll/*.cc libcef_dll/*.mm)
list(FILTER SRC EXCLUDE REGEX "(_win|_linux|_posix_only|/win/|/linux/)")
# The crate links a name of its own on each system. Only a Mac loads the library by hand.
if(APPLE)
  enable_language(OBJCXX)
  set(WRAPPER cef_dll_wrapper)
else()
  list(FILTER SRC EXCLUDE REGEX "(_dylib|\\.mm$)")
  set(WRAPPER libcef_dll_wrapper)
endif()
add_library(libcef_dll_wrapper STATIC ${SRC})
set_target_properties(libcef_dll_wrapper PROPERTIES OUTPUT_NAME ${WRAPPER}
  ARCHIVE_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/libcef_dll_wrapper CXX_STANDARD 20 OBJCXX_STANDARD 20)
target_include_directories(libcef_dll_wrapper PRIVATE ${CMAKE_CURRENT_SOURCE_DIR})
target_compile_definitions(libcef_dll_wrapper PRIVATE WRAPPING_CEF_SHARED ${CEF_COMPILER_DEFINES})
target_compile_options(libcef_dll_wrapper PRIVATE -fno-exceptions -fno-rtti -fPIC)
