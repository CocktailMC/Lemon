cmake_minimum_required(VERSION 3.20)
project(Lemon LANGUAGES C CXX)
find_package(SDL3 3.2 CONFIG QUIET)
add_subdirectory(vendor/Tessel EXCLUDE_FROM_ALL)
add_library(lemon_ui SHARED teakber.cpp)
target_compile_features(lemon_ui PRIVATE cxx_std_20)
target_link_libraries(lemon_ui PRIVATE tessel)
if(TARGET SDL3::SDL3)
    target_link_libraries(lemon_ui PRIVATE SDL3::SDL3)
else()
    # Tessel's fallback lookup populates these cache entries.
    target_include_directories(lemon_ui PRIVATE "${SDL_INCLUDE}")
    target_link_libraries(lemon_ui PRIVATE "${SDL_LIB}")
endif()
set_target_properties(tessel PROPERTIES LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}")
set_target_properties(lemon_ui PROPERTIES BUILD_RPATH "$ORIGIN")

# Reuse the same compiled code for the shared libraries and the standalone
# client. No second implementation of the window loop or renderer.
add_library(lemon_native STATIC $<TARGET_OBJECTS:lemon_ui> $<TARGET_OBJECTS:tessel>)
set_target_properties(lemon_native PROPERTIES LINKER_LANGUAGE CXX)

# Forge JarSplitter hashes the compressed bytes. Keep stock zlib private to
# the installer JVM on systems that provide zlib-ng as libz.so.1.
include(FetchContent)
if(POLICY CMP0135)
    cmake_policy(SET CMP0135 NEW)
endif()
set(ZLIB_BUILD_TESTING OFF)
set(ZLIB_BUILD_STATIC OFF)
set(ZLIB_INSTALL OFF)
FetchContent_Declare(installer_zlib
    URL https://github.com/madler/zlib/releases/download/v1.4/zlib-1.4.tar.gz
        https://zlib.net/zlib-1.4.tar.gz
        https://zlib.net/fossils/zlib-1.4.tar.gz
    URL_HASH SHA256=02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584)
FetchContent_MakeAvailable(installer_zlib)
set_target_properties(zlib PROPERTIES LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}/installer")
add_dependencies(lemon_ui zlib)
add_dependencies(lemon_native zlib)
