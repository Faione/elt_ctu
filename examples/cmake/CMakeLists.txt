cmake_minimum_required(VERSION 3.21)
project(elf_ctu_cmake_example LANGUAGES C)

set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_EXTENSIONS OFF)

set(ELF_CTU_TOOL "" CACHE FILEPATH "Path to the elf-ctu executable")
if(NOT ELF_CTU_TOOL)
  message(FATAL_ERROR "Configure with -DELF_CTU_TOOL=/absolute/path/to/elf-ctu")
endif()

set(COMMON_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../common")
add_library(demo_core STATIC
  "${COMMON_DIR}/src/used.c"
  "${COMMON_DIR}/src/unused.c"
)
target_include_directories(demo_core PUBLIC "${COMMON_DIR}/include")

add_executable(cmake_demo "${COMMON_DIR}/src/main.c")
target_link_libraries(cmake_demo PRIVATE demo_core)
set_property(
  TARGET cmake_demo
  PROPERTY C_LINKER_LAUNCHER "${ELF_CTU_TOOL};link-launcher;--"
)

