const assert = require('node:assert/strict');
const vm = require('node:vm');
const handlers = {}, events = [];
let clock = 0;
class Player {
    paused = false; isConnected = true; currentSrc = 'one';
    getVideoPlaybackQuality() {return {totalVideoFrames:10,droppedVideoFrames:1};}
}
const root = {addEventListener: (name,fn) => (handlers[name] ||= []).push(fn),
    querySelectorAll: () => [],
    chrome:{webview:{postMessage:raw => events.push(JSON.parse(raw))}}};
vm.runInNewContext(require('fs').readFileSync(__dirname+'/../src/media/media_events.js','utf8'),
    {document:root, window:root, top:root, parent:root, addEventListener:root.addEventListener,
     performance:{now:()=>clock}, HTMLMediaElement:Player,
     MutationObserver:class { observe(){} }});
const emit = (p,type) => handlers[type].forEach(fn=>fn({target:p,type}));
const last = key => events.filter(e => e.action===key).at(-1).value;
const a = new Player(), b = new Player();
emit(a,'playing'); emit(a,'waiting'); clock = 250;
emit(b,'playing'); assert.equal(last('playback')[2],0);
clock = 300; emit(a,'playing'); assert.equal(last('playback')[2],300);
a.currentSrc='two'; emit(a,'playing'); assert.equal(last('playback')[2],0);
a.paused=true; emit(a,'pause'); assert.equal(last('media_active'),true);
b.paused=true; emit(b,'pause'); assert.equal(last('media_active'),false);
emit(root,'pagehide'); assert.equal(last('playback'),null);
console.log('Per-player buffering, source change, concurrent playback and cleanup passed');
