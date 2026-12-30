// Exercise exactly the eligibility script executed by Servo's monitor.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const eligible = new Function('document','navigator = {}', fs.readFileSync(
    path.join(__dirname, '../src/engine/servo_idle.js'), 'utf8'));
function check({readyState='complete', media=[], fields=[], opaque=false, pip=null}={}) {
    return eligible({
        readyState, pictureInPictureElement: pip,
        querySelector: () => opaque ? {} : null,
        querySelectorAll: selector => selector === 'audio,video' ? media : fields
    });
}
assert.equal(check(), true);
assert.equal(check({readyState: 'loading'}), false);
assert.equal(check({opaque: true}), false);
assert.equal(check({pip: {}}), false);
assert.equal(check({media: [{muted: true, paused: false}]}), false);
// Since v0.3.3 a paused position alone no longer counts as active playback.
assert.equal(check({media: [{paused: true, currentTime: 20}]}), true);
assert.equal(check({media: [{paused: true, seeking: true, currentTime: 20}]}), false);
assert.equal(check({media: [{paused: true, srcObject: {}}]}), false);
assert.equal(eligible({readyState:'complete', querySelector:()=>null, querySelectorAll:()=>[]},
    {mediaSession:{playbackState:'playing'}}), false);
assert.equal(check({media: [{paused: true, ended: true, currentTime: 20}]}), true);
assert.equal(check({fields: [{defaultValue: '', value: 'draft'}]}), false);
assert.equal(check({fields: [{checked: true, defaultChecked: false}]}), false);
assert.equal(check({fields: [{tagName: 'OPTION', selected: true, defaultSelected: false}]}), false);
const first = {tagName:'OPTION', selected:true, defaultSelected:false,
    closest: () => ({querySelector: s => s === 'option:enabled' ? first : null})};
assert.equal(check({fields:[first]}), true);
assert.equal(check({fields:[{...first}]}), false);
assert.equal(check({fields:[{...first, closest: () => ({multiple:true})}]}), false);
assert.equal(eligible({designMode:'on'}), false);
assert.equal(eligible({pointerLockElement:{}}), false);
console.log('18 Servo idle checks passed');
