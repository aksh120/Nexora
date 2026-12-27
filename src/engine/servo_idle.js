// Return only a boolean. Opaque players, editors and pending input stay alive.
if (navigator.mediaSession?.playbackState === "playing" || document.pointerLockElement || document.designMode === 'on' || document.readyState !== 'complete' ||
    document.querySelector('iframe,frame,object,embed,[contenteditable],input[type=file],a[download]') ||
    document.pictureInPictureElement || document.fullscreenElement) return false;
for (const media of document.querySelectorAll('audio,video')) {
    if (!media.paused || media.seeking || media.srcObject || (!media.ended && media.currentTime > 0)) return false;
}
for (const field of document.querySelectorAll('input,textarea,option')) {
    if (field.tagName === 'OPTION') {
        if (field.selected !== field.defaultSelected) {
            // A single-line select with no selected attribute defaults to
            // the first enabled option. A different selection is a draft.
            const select = field.closest && field.closest('select');
            if (!field.selected || !select || select.multiple || select.size > 1 ||
                select.querySelector('option[selected]') ||
                select.querySelector('option:enabled') !== field) return false;
        }
    } else if (field.value !== field.defaultValue || field.checked !== field.defaultChecked) return false;
}
return true;
