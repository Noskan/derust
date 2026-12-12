cmake_minimum_required(VERSION 3.24)

if(WIN32)
  set(_tm_default_backend "D3D9")
else()
  set(_tm_default_backend "WEBGPU")
endif()
set(TM_BACKEND "${_tm_default_backend}" CACHE STRING "Client GPU backend: D3D9, NULL, or WEBGPU")
set(WGPU_NATIVE_DIR "$ENV{HOME}/.local/wgpu-native" CACHE PATH "Path to wgpu-native SDK (include/webgpu and lib/)")

if(WIN32 AND TM_BACKEND STREQUAL "D3D9")
  set(_tm_directx_include_dir "${CMAKE_CURRENT_SOURCE_DIR}/third_party/directx/Include")
  set(_tm_directx_lib_dir "${CMAKE_CURRENT_SOURCE_DIR}/third_party/directx/Lib")
  file(TO_NATIVE_PATH "${_tm_directx_include_dir}" _tm_directx_include_native)
  file(TO_NATIVE_PATH "${_tm_directx_lib_dir}" _tm_directx_lib_native)

  set(_tm_directx_props "${CMAKE_CURRENT_BINARY_DIR}/tm_directx.props")
  file(WRITE "${_tm_directx_props}" "<?xml version=\"1.0\" encoding=\"utf-8\"?>
<Project xmlns=\"http://schemas.microsoft.com/developer/msbuild/2003\">
  <PropertyGroup>
    <IncludePath>$(IncludePath);${_tm_directx_include_native}</IncludePath>
    <LibraryPath>$(LibraryPath);${_tm_directx_lib_native}</LibraryPath>
  </PropertyGroup>
</Project>
")

  add_library(tm_directx INTERFACE)
  target_link_libraries(tm_directx
    INTERFACE
      d3d9
      d3dx9
      dinput8
      dsound
      dxguid
      $<$<CXX_COMPILER_ID:MSVC>:legacy_stdio_definitions>
  )
endif()

add_library(tm_crypto INTERFACE)

target_include_directories(tm_crypto
  INTERFACE
    ${CMAKE_CURRENT_SOURCE_DIR}/src
)

# Biblioteca estática Safe Rust (services/tmclient-ffi -> 11 crates tmclient-*).
find_program(CARGO_EXECUTABLE cargo REQUIRED)
if(EMSCRIPTEN)
  set(_tmclient_rust_target "wasm32-unknown-emscripten")
  set(_tmclient_ffi_archive "${CMAKE_SOURCE_DIR}/services/target/${_tmclient_rust_target}/release/libtmclient_ffi.a")
elseif(WIN32)
  if(MSVC)
    set(_tmclient_rust_target "i686-pc-windows-msvc")
    set(_tmclient_ffi_archive "${CMAKE_SOURCE_DIR}/services/target/${_tmclient_rust_target}/release/tmclient_ffi.lib")
  else()
    set(_tmclient_rust_target "i686-pc-windows-gnu")
    set(_tmclient_ffi_archive "${CMAKE_SOURCE_DIR}/services/target/${_tmclient_rust_target}/release/libtmclient_ffi.a")
  endif()
else()
  set(_tmclient_rust_target "x86_64-unknown-linux-gnu")
  set(_tmclient_ffi_archive "${CMAKE_SOURCE_DIR}/services/target/${_tmclient_rust_target}/release/libtmclient_ffi.a")
endif()

file(GLOB_RECURSE _tmclient_rust_sources CONFIGURE_DEPENDS
  "${CMAKE_SOURCE_DIR}/services/tmclient-net/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-net/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-common/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-common/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-gameplay/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-gameplay/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-world/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-world/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-inventory/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-inventory/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-combat/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-combat/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-scene/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-scene/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ui/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ui/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-assets/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-assets/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-entities/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-entities/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-vfx/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-vfx/Cargo.toml"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ffi/src/*.rs"
  "${CMAKE_SOURCE_DIR}/services/tmclient-ffi/Cargo.toml"
)

add_custom_command(
  OUTPUT "${_tmclient_ffi_archive}"
  COMMAND "${CARGO_EXECUTABLE}" build
    --manifest-path "${CMAKE_SOURCE_DIR}/services/Cargo.toml"
    --release
    --target "${_tmclient_rust_target}"
    -p tmclient-ffi
    --locked
  DEPENDS ${_tmclient_rust_sources} "${CMAKE_SOURCE_DIR}/services/Cargo.lock"
  WORKING_DIRECTORY "${CMAKE_SOURCE_DIR}/services"
  COMMENT "Building Safe Rust staticlib tmclient-ffi (${_tmclient_rust_target})"
  VERBATIM
)

add_custom_target(tmclient_ffi_build DEPENDS "${_tmclient_ffi_archive}")

add_library(tmclient_ffi INTERFACE)
add_dependencies(tmclient_ffi tmclient_ffi_build)
if(WIN32)
  target_link_libraries(tmclient_ffi
    INTERFACE
      "${_tmclient_ffi_archive}"
      ntdll
      userenv
      ws2_32
      dbghelp
      synchronization
  )
else()
  target_link_libraries(tmclient_ffi
    INTERFACE
      "${_tmclient_ffi_archive}"
  )
endif()

set(TMPROJECT_SOURCES
  src/common/Basedef.cpp
  src/common/BaseCombat.cpp
  src/common/BaseItem.cpp
  src/common/BaseWorld.cpp
  src/common/ProtocolLayoutCheck.cpp
  src/core/EventTranslator.cpp
  src/core/NewApp.cpp
  src/core/TMGlobal.cpp
  src/core/TMLog.cpp
  src/core/TMProject.cpp
  src/core/TMUtil.cpp
  src/core/TimerManager.cpp
  src/effects/TMEffect.cpp
  src/effects/TMEffectBillBoard.cpp
  src/effects/TMEffectBillBoard2.cpp
  src/effects/TMEffectBillBoard3.cpp
  src/effects/TMEffectBillBoard4.cpp
  src/effects/TMEffectCharge.cpp
  src/effects/TMEffectDust.cpp
  src/effects/TMEffectFirework.cpp
  src/effects/TMEffectGold.cpp
  src/effects/TMEffectLevelUp.cpp
  src/effects/TMEffectMesh.cpp
  src/effects/TMEffectMeshRotate.cpp
  src/effects/TMEffectParticle.cpp
  src/effects/TMEffectSWSwing.cpp
  src/effects/TMEffectSkinMesh.cpp
  src/effects/TMEffectSpark.cpp
  src/effects/TMEffectSpark2.cpp
  src/effects/TMEffectStart.cpp
  src/effects/TMFireEffect.cpp
  src/entities/TMArrow.cpp
  src/entities/TMBike.cpp
  src/entities/TMButterFly.cpp
  src/entities/TMCannon.cpp
  src/entities/TMDrop.cpp
  src/entities/TMDust.cpp
  src/entities/TMFish.cpp
  src/entities/TMFlail.cpp
  src/entities/TMFloat.cpp
  src/entities/TMHuman.cpp
  src/entities/TMHuman_FrameMove.cpp
  src/entities/TMHuman_Render.cpp
  src/entities/TMHuman_Animation.cpp
  src/entities/TMHuman_Combat.cpp
  src/entities/TMHuman_Effects.cpp
  src/entities/TMHuman_Packets.cpp
  src/entities/TMItem.cpp
  src/entities/TMLeaf.cpp
  src/entities/TMShade.cpp
  src/gameplay/Mission.cpp
  src/gameplay/MrItemMix.cpp
  src/net/CPSock.cpp
  src/render/CFrame.cpp
  src/render/CMesh.cpp
  src/render/D3DDevice.cpp
  src/render/D3DEnumeration.cpp
  src/render/DXUtil.cpp
  src/render/GeomObject.cpp
  src/render/JBlur.cpp
  src/render/MeshManager.cpp
  src/render/RenderDevice.cpp
  src/render/RenderDevice_Geom.cpp
  src/render/RenderDevice_Rect.cpp
  src/render/RenderDevice_Shaders.cpp
  src/render/TMCamera.cpp
  src/render/TMFont2.cpp
  src/render/TMFont3.cpp
  src/render/TMLight.cpp
  src/render/TMMesh.cpp
  src/render/TMSkinMesh.cpp
  src/render/TextureManager.cpp
  src/scene/ObjectManager.cpp
  src/scene/TMDemoScene.cpp
  src/scene/TMFieldScene.cpp
  src/scene/TMFieldScene_FrameMove.cpp
  src/scene/TMFieldScene_Init.cpp
  src/scene/TMFieldScene_Combat.cpp
  src/scene/TMFieldScene_AutoSkill.cpp
  src/scene/TMFieldScene_Items.cpp
  src/scene/TMFieldScene_Input.cpp
  src/scene/TMFieldScene_Packets.cpp
  src/scene/TMFieldScene_PacketAttack.cpp
  src/scene/TMFieldScene_PacketItems.cpp
  src/scene/TMFieldScene_UI.cpp
  src/scene/TMFieldScene_Controls.cpp
  src/scene/TMFieldScene_HUD.cpp
  src/scene/TMFieldScene_MsgBox.cpp
  src/scene/TMFieldScene_Panels.cpp
  src/scene/TMObject.cpp
  src/scene/TMObjectContainer.cpp
  src/scene/TMScene.cpp
  src/scene/TMScene_Ground.cpp
  src/scene/TMScene_Packets.cpp
  src/scene/TMScene_Resources.cpp
  src/scene/TMSelectCharScene.cpp
  src/scene/TMSelectServerScene.cpp
  src/scene/TreeNode.cpp
  src/skills/TMSkillBash.cpp
  src/skills/TMSkillCure.cpp
  src/skills/TMSkillDoubleSwing.cpp
  src/skills/TMSkillExplosion2.cpp
  src/skills/TMSkillFire.cpp
  src/skills/TMSkillFlash.cpp
  src/skills/TMSkillFreezeBlade.cpp
  src/skills/TMSkillHaste.cpp
  src/skills/TMSkillHeal.cpp
  src/skills/TMSkillHeavenDust.cpp
  src/skills/TMSkillHolyTouch.cpp
  src/skills/TMSkillIceSpear.cpp
  src/skills/TMSkillJudgement.cpp
  src/skills/TMSkillLusterFurnish.cpp
  src/skills/TMSkillMagicArrow.cpp
  src/skills/TMSkillMagicShield.cpp
  src/skills/TMSkillMeteorStorm.cpp
  src/skills/TMSkillPoison.cpp
  src/skills/TMSkillSlowSlash.cpp
  src/skills/TMSkillSnow.cpp
  src/skills/TMSkillSpChange.cpp
  src/skills/TMSkillSpeedUp.cpp
  src/skills/TMSkillThunderBolt.cpp
  src/skills/TMSkillTownPortal.cpp
  src/ui/ImGuiOverlay.cpp
  src/ui/QolHub.cpp
  src/ui/SControl.cpp
  src/ui/SControl_Buttons.cpp
  src/ui/SControl_List.cpp
  src/ui/SControl_Text.cpp
  src/ui/SControlContainer.cpp
  src/ui/SGrid.cpp
  src/ui/SGrid_Input.cpp
  src/ui/SGrid_Tooltip.cpp
  src/ui/SGrid_Trade.cpp
  src/world/TMGate.cpp
  src/world/TMGround.cpp
  src/world/TMGround_Render.cpp
  src/world/TMGround_Tables.cpp
  src/world/TMHouse.cpp
  src/world/TMRain.cpp
  src/world/TMSea.cpp
  src/world/TMShip.cpp
  src/world/TMSky.cpp
  src/world/TMSnow.cpp
  src/world/TMSun.cpp
  src/world/TMTree.cpp
)

if(WIN32)
  list(APPEND TMPROJECT_SOURCES
    src/audio/DirShow.cpp
    src/audio/dsutil.cpp
    src/audio/TMVideoWnd.cpp
    src/resources/TMProject.rc
  )
  set(TMPROJECT_IMGUI_SOURCES
    third_party/imgui/imgui.cpp
    third_party/imgui/imgui_draw.cpp
    third_party/imgui/imgui_tables.cpp
    third_party/imgui/imgui_widgets.cpp
    third_party/imgui/backends/imgui_impl_dx9.cpp
    third_party/imgui/backends/imgui_impl_win32.cpp
  )
  add_executable(TMProject WIN32 ${TMPROJECT_SOURCES} ${TMPROJECT_IMGUI_SOURCES})
else()
  list(APPEND TMPROJECT_SOURCES
    src/platform/vfs.cpp
    src/platform/d3dx_compat.cpp
    src/platform/font_ft2.cpp
    src/platform/net_transport.cpp
    src/platform/audio_sdl.cpp
    src/platform/audio_compat.cpp
    src/platform/sdl_host.cpp
  )
  if(TM_BACKEND STREQUAL "NULL")
    list(APPEND TMPROJECT_SOURCES src/platform/d3d9_null.cpp)
  elseif(TM_BACKEND STREQUAL "WEBGPU")
    list(APPEND TMPROJECT_SOURCES
      src/platform/d3d9_wgpu/tex_decode.cpp
      src/platform/d3d9_wgpu/d3d9_wgpu.cpp
      src/platform/imgui_d3d9_sdl.cpp
    )
  endif()
  set(TMPROJECT_IMGUI_SOURCES
    third_party/imgui/imgui.cpp
    third_party/imgui/imgui_draw.cpp
    third_party/imgui/imgui_tables.cpp
    third_party/imgui/imgui_widgets.cpp
  )
  add_executable(TMProject ${TMPROJECT_SOURCES} ${TMPROJECT_IMGUI_SOURCES})
endif()

if(WIN32 AND TM_BACKEND STREQUAL "D3D9")
  set_target_properties(TMProject PROPERTIES
    VS_USER_PROPS "${_tm_directx_props}"
  )
endif()

target_include_directories(TMProject
  PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/src
    ${CMAKE_CURRENT_SOURCE_DIR}/third_party/imgui
    ${CMAKE_CURRENT_SOURCE_DIR}/third_party/imgui/backends
)

if(NOT WIN32)
  target_include_directories(TMProject
    BEFORE PRIVATE
      ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/compat_inc
  )
endif()

target_compile_features(TMProject PRIVATE cxx_std_17)

if(WIN32)
  target_compile_definitions(TMProject
    PRIVATE
      WIN32
      _WINDOWS
      _MBCS
      _CRT_SECURE_NO_WARNINGS
      _WINSOCK_DEPRECATED_NO_WARNINGS
      $<$<CONFIG:Debug>:_DEBUG>
      $<$<CONFIG:Release>:NDEBUG>
  )
  target_compile_options(TMProject
    PRIVATE
      $<$<CXX_COMPILER_ID:MSVC>:/W3 /permissive->
      $<$<NOT:$<CXX_COMPILER_ID:MSVC>>:-fno-strict-aliasing -mstackrealign>
  )
else()
  target_compile_definitions(TMProject
    PRIVATE
      $<$<CONFIG:Debug>:_DEBUG>
      $<$<CONFIG:Release>:NDEBUG>
      $<$<STREQUAL:${TM_BACKEND},WEBGPU>:TM_BACKEND_WEBGPU>
  )
  target_compile_options(TMProject
    PRIVATE
      -fno-strict-aliasing
      -Wno-unknown-pragmas
      -Wno-writable-strings
      -Wno-format-security
      -Wno-switch
      -Wno-unused-value
      -Wno-deprecated-declarations
      -Wno-invalid-source-encoding
      -Wno-c++11-narrowing
  )
endif()

target_precompile_headers(TMProject
  PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/src/core/pch.h
)

set_source_files_properties(
  ${CMAKE_CURRENT_SOURCE_DIR}/src/render/D3DEnumeration.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/render/DXUtil.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/vfs.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3dx_compat.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/font_ft2.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/net_transport.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/audio_sdl.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/sdl_host.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3d9_null.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3d9_wgpu/tex_decode.cpp
  ${CMAKE_CURRENT_SOURCE_DIR}/src/platform/d3d9_wgpu/d3d9_wgpu.cpp
  ${TMPROJECT_IMGUI_SOURCES}
  PROPERTIES
    SKIP_PRECOMPILE_HEADERS ON
)

if(WIN32)
  target_link_libraries(TMProject
    PRIVATE
      w2_shared
      tm_directx
      tm_crypto
      tmclient_ffi
      dwmapi
      wininet
      ws2_32
      imm32
      winmm
      iphlpapi
      strmiids
  )
else()
  if(EMSCRIPTEN)
    target_compile_options(TMProject
      PRIVATE
        --use-port=sdl2
        --use-port=freetype
        --use-port=emdawnwebgpu
    )
    target_link_libraries(TMProject
      PRIVATE
        w2_shared
        tm_crypto
        tmclient_ffi
    )
    target_link_options(TMProject
      PRIVATE
        --use-port=sdl2
        --use-port=freetype
        --use-port=emdawnwebgpu
        -lwebsocket.js
        -sALLOW_MEMORY_GROWTH=1
        -sINITIAL_MEMORY=268435456
        -sMAXIMUM_MEMORY=2147483648
        -sSTACK_SIZE=8388608
        -sFORCE_FILESYSTEM=1
        -sMODULARIZE=1
        -sEXPORT_NAME=createDerustModule
        "-sEXPORTED_RUNTIME_METHODS=['FS','ccall','cwrap','UTF8ToString','stringToUTF8']"
        "-sEXPORTED_FUNCTIONS=['_main','_tm_web_start','_tm_vfs_register_manifest_entry']"
    )
    set_target_properties(TMProject PROPERTIES SUFFIX ".js")
  else()
    find_package(PkgConfig REQUIRED)
    pkg_check_modules(SDL2 REQUIRED IMPORTED_TARGET sdl2)
    pkg_check_modules(FREETYPE REQUIRED IMPORTED_TARGET freetype2)
    target_link_libraries(TMProject
      PRIVATE
        w2_shared
        tm_crypto
        tmclient_ffi
        PkgConfig::SDL2
        PkgConfig::FREETYPE
        pthread
        dl
        m
    )
    if(TM_BACKEND STREQUAL "WEBGPU")
      target_include_directories(TMProject PRIVATE "${WGPU_NATIVE_DIR}/include")
      target_link_libraries(TMProject PRIVATE "${WGPU_NATIVE_DIR}/lib/libwgpu_native.so")
      set_target_properties(TMProject PROPERTIES
        BUILD_RPATH "${WGPU_NATIVE_DIR}/lib"
        INSTALL_RPATH "${WGPU_NATIVE_DIR}/lib"
      )
    endif()
  endif()
endif()

target_link_options(TMProject
  PRIVATE
    $<$<CXX_COMPILER_ID:MSVC>:/SAFESEH:NO /RELEASE /PDBALTPATH:%_PDB%>
    $<$<AND:$<CXX_COMPILER_ID:MSVC>,$<CONFIG:Debug>>:/NODEFAULTLIB:msvcrt>
    $<$<AND:$<CXX_COMPILER_ID:MSVC>,$<CONFIG:Release>>:/OPT:REF /OPT:ICF>
)

source_group(TREE ${CMAKE_CURRENT_SOURCE_DIR}/src FILES ${TMPROJECT_SOURCES})
