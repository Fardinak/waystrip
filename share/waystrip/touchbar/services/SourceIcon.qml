import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Services.Mpris

// Where `player` is playing from: the site for a browser tab, with the icon
// the browser keeps for it (Firefox, Zen and LibreWolf), else the app.
Item {
    id: root

    property MprisPlayer player: null

    // Lookups aren't reactive; reading the list repeats them once it has loaded.
    readonly property var app: player && DesktopEntries.applications.values.length > 0
        ? lookup(player.desktopEntry) ?? lookup(player.identity) : null
    // The tab's address; empty unless the player is a browser.
    readonly property string url: app?.categories.includes("WebBrowser") ? String(player?.metadata["xesam:url"] ?? "") : ""
    // Such as "https://www.youtube.com".
    readonly property string site: /^https?:\/\/[^\/?#]+/.exec(url)?.[0] ?? ""
    readonly property string siteName: site.replace(/^https?:\/\/(www\.)?/, "")

    // Icons found so far, by site.
    property var siteIcons: ({})
    // An image source, or empty.
    readonly property string icon: siteIcons[site] ? "file://" + siteIcons[site]
                                 : app?.icon ? Quickshell.iconPath(app.icon, true) : ""

    // A browser may store a new site's icon only after it starts to play, so
    // each track asks again until there is one.
    readonly property string track: site + "\n" + (player?.trackTitle ?? "") + "\n" + (player?.isPlaying ?? false)
    onTrackChanged: find()
    Component.onCompleted: find()

    // An empty name would match some unrelated app.
    function lookup(name) { return name ? DesktopEntries.heuristicLookup(name) : null }

    function find() {
        if (site && !siteIcons[site] && !finder.running) {
            finder.site = site
            finder.running = true
        }
    }

    Process {
        id: finder
        property string site
        command: ["python3", Quickshell.shellPath("scripts/site-icon.py"), site, Quickshell.cachePath("site-icons")]
        stdout: StdioCollector {
            onStreamFinished: {
                const path = text.trim()
                if (path)
                    root.siteIcons = Object.assign({}, root.siteIcons, { [finder.site]: path })
            }
        }
        // The site may have changed meanwhile.
        onExited: if (site !== root.site) root.find()
    }
}
