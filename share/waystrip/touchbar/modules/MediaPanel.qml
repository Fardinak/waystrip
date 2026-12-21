import QtQuick
import qs.components
import qs.services

// What's playing: artwork, title and artist, a bar to seek with, and the
// playback keys. Only there while something plays (see services/NowPlaying).
// Unlike the media keys, these act on the player shown.
Item {
    id: panel

    readonly property var player: media.player
    property bool shown: true

    enabled: shown && player !== null
    opacity: enabled ? 1 : 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: 160 } }

    NowPlaying { id: media }
    SourceIcon { id: origin; player: media.player }

    Rectangle {
        id: card
        anchors { left: parent.left; right: keys.left; rightMargin: 3; top: parent.top; bottom: parent.bottom }
        radius: 10
        color: "#1c1c1e"

        // Squared off where the keys join on.
        Rectangle {
            anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
            width: card.radius
            color: card.color
        }

        Item {
            id: art
            anchors { left: parent.left; leftMargin: 6; verticalCenter: parent.verticalCenter }
            width: 40; height: 40

            // Without artwork the source's icon takes its place.
            readonly property bool iconOnly: cover.source == "" && badge.status === Image.Ready

            Rectangle {
                anchors.fill: parent
                color: "#3a3a3c"
                visible: cover.status !== Image.Ready && !art.iconOnly
                Icon { anchors.centerIn: parent; name: "music"; size: 24; opacity: 0.7 }
            }
            Image {
                id: cover
                anchors.fill: parent
                source: panel.player?.trackArtUrl ?? ""
                sourceSize: Qt.size(width, height)
                fillMode: Image.PreserveAspectCrop
                clip: true
                asynchronous: true
                retainWhileLoading: true
            }
            // Rounds the corners by covering them: the bar is drawn in
            // software, which has no masks.
            Rectangle {
                anchors { fill: parent; margins: -4 }
                color: "transparent"
                radius: 10
                border.color: card.color; border.width: 4
                visible: !art.iconOnly
            }

            // The site or app it plays from, on the artwork's corner.
            Image {
                id: badge
                visible: status === Image.Ready
                width: art.iconOnly ? 36 : 20; height: width
                x: art.iconOnly ? 2 : art.width - 14
                y: art.iconOnly ? 2 : art.height - 16
                source: origin.icon
                sourceSize: Qt.size(48, 48)
                fillMode: Image.PreserveAspectFit
                smooth: true
                mipmap: true
            }
        }

        Column {
            anchors { left: art.right; leftMargin: 18; right: seek.left; rightMargin: 18
                      verticalCenter: parent.verticalCenter }
            spacing: -1

            Text {
                width: parent.width
                text: panel.player?.trackTitle || panel.player?.identity || ""
                textFormat: Text.PlainText
                color: "white"
                elide: Text.ElideRight
                maximumLineCount: 1
                font.pixelSize: 19
                font.weight: Font.Medium
            }
            Text {
                visible: text !== ""
                width: parent.width
                text: panel.player?.trackArtist || origin.siteName
                textFormat: Text.PlainText
                color: "#aeaeb2"
                elide: Text.ElideRight
                maximumLineCount: 1
                font.pixelSize: 16
            }
        }

        // Live streams have no length, and leave the room to the title.
        SeekBar {
            id: seek
            anchors { right: parent.right; rightMargin: 20; top: parent.top; bottom: parent.bottom }
            player: panel.player
            visible: (player?.lengthSupported ?? false) && length > 0
            width: visible ? parent.width * 0.6 : 0
        }
    }

    Row {
        id: keys
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        spacing: 3

        component MediaKey: TapKey {
            iconSize: 32
            width: 84; height: keys.height
            first: false; last: false
        }

        MediaKey {
            icon: "previous"
            enabled: panel.player?.canGoPrevious ?? false
            onTapped: panel.player.previous()
        }
        MediaKey {
            icon: panel.player?.isPlaying ? "pause" : "play"
            enabled: panel.player?.canTogglePlaying ?? false
            onTapped: panel.player.togglePlaying()
        }
        MediaKey {
            icon: "next"
            last: true
            enabled: panel.player?.canGoNext ?? false
            onTapped: panel.player.next()
        }
    }
}
