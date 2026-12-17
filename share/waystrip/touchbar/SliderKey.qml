import QtQuick

// A key for a level (see VolumeLevel, BacklightLevel). Press and slide
// sideways to change it with `host`'s slider; what a tap does is up to
// onTapped.
TapKey {
    id: key

    property var level
    // The ControlStrip that shows the slider.
    property Item host

    icon: level?.icon ?? ""

    DragHandler {
        target: null
        yAxis.enabled: false
        onActiveChanged: {
            if (active)
                key.host.beginSlide(key.level, key.mapToItem(key.host, centroid.pressPosition.x, 0).x)
            else
                key.host.endSlide()
        }
        onTranslationChanged: if (active) key.host.slideBy(translation.x)
    }
}
