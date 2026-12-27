cmake_minimum_required(VERSION 3.16)
project(videowallpaper LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 REQUIRED COMPONENTS Core Gui Qml Quick OpenGL)

set(WALLPAPER_ENGINE_LIB "${CMAKE_CURRENT_SOURCE_DIR}/target/release/libwallpaper_engine_ai.so"
    CACHE FILEPATH "Path to the Rust cdylib")

get_target_property(_qt6_gui_include_root Qt6::Gui INTERFACE_INCLUDE_DIRECTORIES)
list(GET _qt6_gui_include_root 0 _qt6_gui_include_root)

add_library(videowallpaperplugin SHARED plugin/videowallpaperplugin.cpp)
target_include_directories(videowallpaperplugin PRIVATE "${_qt6_gui_include_root}/${Qt6_VERSION}")
target_link_libraries(videowallpaperplugin PRIVATE
    Qt6::Core Qt6::Gui Qt6::Qml Qt6::Quick Qt6::OpenGL
    "${WALLPAPER_ENGINE_LIB}")
set_target_properties(videowallpaperplugin PROPERTIES
    LIBRARY_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/org/badcannon/videowallpaper"
    INSTALL_RPATH "$ORIGIN"
    BUILD_RPATH "$ORIGIN")

install(TARGETS videowallpaperplugin
    LIBRARY DESTINATION share/qt6/qml/org/badcannon/videowallpaper)
install(FILES plugin/qmldir "${WALLPAPER_ENGINE_LIB}"
    DESTINATION share/qt6/qml/org/badcannon/videowallpaper)
