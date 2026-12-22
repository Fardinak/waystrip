import QtQuick
import qs.components
import qs.services

// What's playing: artwork, title and artist over a bar to seek with, and
// the playback keys. Only there while something plays or was just paused (see
// services/NowPlaying). Small, it's the artwork, which opens it, and
// play/pause. Unlike the media keys, these act on the player shown.
Panel {
    id: panel

    readonly property var player: media.player

    active: player !== null
    wantsFull: media.current
    miniWidth: 171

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

        // Fills the card from the artwork on, behind the text. Live streams have
        // no length to show.
        SeekBar {
            id: seek
            anchors { left: art.right; right: parent.right; top: parent.top; bottom: parent.bottom }
            player: panel.player
            opacity: panel.full ? 1 : 0
            visible: (player?.lengthSupported ?? false) && length > 0
        }

        Item {
            id: art
            anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
            width: panel.full ? height : 84
            clip: true

            // Without artwork the source's icon takes its place.
            readonly property bool iconOnly: cover.source == "" && badge.status === Image.Ready

            Rectangle {
                anchors.fill: parent
                color: art.iconOnly ? "#2c2c2e" : "#3a3a3c"
                Icon {
                    visible: !art.iconOnly
                    anchors.centerIn: parent
                    name: "music"; size: 28; opacity: 0.7
                }
            }
            Image {
                id: cover
                anchors.fill: parent
                source: panel.player?.trackArtUrl ?? ""
                sourceSize: Qt.size(84, 84)
                fillMode: Image.PreserveAspectCrop
                clip: true
                asynchronous: true
                retainWhileLoading: true
            }
            // How far it is, while there is no seek bar.
            Rectangle {
                visible: !panel.full && seek.visible
                anchors.bottom: parent.bottom
                width: parent.width * seek.progress; height: 4
                color: "white"
            }
            // Rounds the left corners by covering them with the bar's black:
            // it is drawn in software, which has no masks. The right side is
            // clipped off.
            Rectangle {
                anchors { fill: parent; margins: -4; rightMargin: -20 }
                color: "transparent"
                radius: card.radius + 4
                border.color: "black"; border.width: 4
            }

            // The site or app it plays from, in the artwork's corner.
            Image {
                id: badge
                visible: status === Image.Ready
                width: art.iconOnly ? 34 : 18; height: width
                x: art.iconOnly ? (art.width - width) / 2 : art.width - width - 3
                y: art.iconOnly ? (art.height - height) / 2 : art.height - height - 3
                source: origin.icon
                sourceSize: Qt.size(48, 48)
                fillMode: Image.PreserveAspectFit
                smooth: true
                mipmap: true
            }
            TapHandler { enabled: !panel.full; onTapped: panel.expand() }
        }

        Column {
            visible: panel.full
            anchors { left: art.right; leftMargin: 16; right: parent.right
                      rightMargin: (seek.visible ? seek.timesWidth : 0) + 18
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
                color: "#c7c7cc"
                elide: Text.ElideRight
                maximumLineCount: 1
                font.pixelSize: 16
            }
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
            visible: panel.full
            icon: "previous"
            enabled: panel.player?.canGoPrevious ?? false
            onTapped: panel.player.previous()
        }
        MediaKey {
            icon: panel.player?.isPlaying ? "pause" : "play"
            last: !panel.full
            enabled: panel.player?.canTogglePlaying ?? false
            onTapped: panel.player.togglePlaying()
        }
        MediaKey {
            visible: panel.full
            icon: "next"
            last: true
            enabled: panel.player?.canGoNext ?? false
            onTapped: panel.player.next()
        }
    }
}
