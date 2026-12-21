import QtQuick
import qs.components
import qs.services

// What's playing: artwork, title and artist over a bar to seek with, and
// the playback keys. Only there while something plays (see services/NowPlaying).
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

        // Fills the card from the artwork on, behind the text. Live streams have
        // no length to show.
        SeekBar {
            id: seek
            anchors { left: art.right; right: parent.right; top: parent.top; bottom: parent.bottom }
            player: panel.player
            visible: (player?.lengthSupported ?? false) && length > 0
        }

        Item {
            id: art
            anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
            width: height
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
                sourceSize: Qt.size(width, height)
                fillMode: Image.PreserveAspectCrop
                clip: true
                asynchronous: true
                retainWhileLoading: true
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
        }

        Column {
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
