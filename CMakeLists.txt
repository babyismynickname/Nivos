# Nivos 引擎：一个静态库加一组着色器。
# 游戏的 CMakeLists 里 add_subdirectory(这个文件夹 nivos)，再对自己的程序调 nivos_app(名字)。
cmake_minimum_required(VERSION 3.24)
project(nivos CXX)
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>" CACHE STRING "" FORCE) # 不用另装运行库
set(NIVOS_OUT ${CMAKE_BINARY_DIR}/bin CACHE INTERNAL "")
set(NIVOS_DIR ${CMAKE_CURRENT_SOURCE_DIR})

list(APPEND CMAKE_PREFIX_PATH ${NIVOS_DIR}/third_party/SDL3/cmake)
find_package(SDL3 REQUIRED CONFIG GLOBAL)
find_program(DXC dxc HINTS "$ENV{ProgramFiles\(x86\)}/Windows Kits/10/bin/10.0.26100.0/x64" "$ENV{WindowsSdkVerBinPath}/x64" REQUIRED)

add_library(nivos STATIC src/scene.cpp src/parts.cpp src/nav.cpp src/render.cpp src/art.cpp src/edit.cpp src/model.cpp src/pics.cpp src/app.cpp)
target_include_directories(nivos PUBLIC src PRIVATE third_party/cgltf)
target_link_libraries(nivos PUBLIC SDL3::SDL3 PRIVATE windowscodecs ole32)
target_compile_features(nivos PUBLIC cxx_std_20)
target_compile_options(nivos PUBLIC /utf-8 /W3 /MP)
target_compile_definitions(nivos PUBLIC NOMINMAX _CRT_SECURE_NO_WARNINGS)

# 着色器：文件名 + 开关 → 一份 .dxil。工作目录用相对路径，免得中文路径出问题
set(SHADERS)
function(shader file stage)
    set(name ${file})
    set(defs)
    if(ARGN)
        string(JOIN "_" tail ${ARGN})
        set(name ${file}.${tail})
        foreach(d ${ARGN})
            list(APPEND defs -D ${d}=1)
        endforeach()
    endif()
    add_custom_command(OUTPUT ${NIVOS_OUT}/shaders/${name}.dxil
        COMMAND ${CMAKE_COMMAND} -E make_directory ${NIVOS_OUT}/shaders
        COMMAND ${DXC} -nologo -T ${stage}_6_0 -E main ${defs} shaders/${file}.hlsl -Fo ${NIVOS_OUT}/shaders/${name}.dxil
        DEPENDS ${NIVOS_DIR}/shaders/${file}.hlsl ${NIVOS_DIR}/shaders/common.hlsli ${NIVOS_DIR}/shaders/post.hlsli
        WORKING_DIRECTORY ${NIVOS_DIR} VERBATIM)
    set(SHADERS ${SHADERS} ${NIVOS_OUT}/shaders/${name}.dxil PARENT_SCOPE)
endfunction()
shader(scene.vert vs)
shader(scene.vert vs SHADOW)
shader(scene.vert vs WHO)
shader(scene.frag ps)
shader(scene.frag ps CUT)
shader(scene.frag ps UNLIT)
shader(shadow.frag ps)
shader(shadow.frag ps CUT)
shader(pick.frag ps)
shader(pet.vert vs)
shader(pet.vert vs LINE)
shader(pet.frag ps)
shader(pet.frag ps LINE)
shader(post.vert vs)
shader(comp.frag ps)
shader(bright.frag ps)
shader(blur.frag ps)
shader(fin.frag ps)
add_custom_target(shaders DEPENDS ${SHADERS})
add_dependencies(nivos shaders)

# 游戏的程序：接上引擎，程序和 SDL3.dll、着色器放在同一个 bin 里
function(nivos_app name)
    target_link_libraries(${name} PRIVATE nivos)
    set_target_properties(${name} PROPERTIES RUNTIME_OUTPUT_DIRECTORY $<1:${NIVOS_OUT}>)
    add_custom_command(TARGET ${name} POST_BUILD COMMAND ${CMAKE_COMMAND} -E copy_if_different $<TARGET_FILE:SDL3::SDL3> ${NIVOS_OUT})
endfunction()
