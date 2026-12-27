import QtQuick
import org.kde.plasma.plasmoid
import org.badcannon.videowallpaper

WallpaperItem {
    id: root

    VideoSurface {
        anchors.fill: parent
    }
}
