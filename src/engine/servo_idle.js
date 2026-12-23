// Return only a boolean. Opaque players, editors and pending input stay alive.
if (document.readyState !== 'complete' ||
    document.querySelector('iframe,frame,object,embed,[contenteditable],input[type=file],a[download]') ||
    document.pictureInPictureElement || document.fullscreenElement) return false;
for (const media of document.querySelectorAll('audio,video')) {
    if (!media.paused || media.seeking || media.srcObject || (!media.ended && media.currentTime > 0)) return false;
}
for (const field of document.querySelectorAll('input,textarea,option')) {
    if (field.tagName === 'OPTION') {
        if (field.selected !== field.defaultSelected) return false;
    } else if (field.value !== field.defaultValue || field.checked !== field.defaultChecked) return false;
}
return true;
