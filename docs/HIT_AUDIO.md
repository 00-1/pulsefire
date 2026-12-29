# What reaches the ear

This is a model of the archive before the change, for a plain target at
48 kHz, zero offsets and a steady 816-sample output delay. It is not a
microphone recording. Let sample zero be the physical edge. For every
sample n through 14400, add the song at its own clock, the click starting
at 816 plus input and queue delay, and the voices below. The early click
path can beat the judge. Mixer pickups are 48 frames apart within a
callback. A poll at 72 Hz can add about 0 to 667 frames. A trigger
timestamp alone cannot tell us the poll, buffer, variant or aim history.

| Absolute error in ms | Beat sample for early / late | Perfect | Great | Good |
|---|---|---|---|---|
| 0 | 0 / 0 | B | J | J |
| 20 | 960 / -960 | B | J | J |
| 40 | 1920 / -1920 | B | J | J |
| 70 | 3360 / -3360 | B | J | J |

B means a filed note, if armed or already confirmed when the mixer
writes that sample. For negative numbers part has already sounded.
Otherwise use J, the first mixer pickup after judgement plus output
delay. No beat wait for J. The song's note, when present, starts at B.
For Great and Good an armed Perfect can already be audible from B
until cancellation reaches the mixer, followed by a 48-frame fade.
There is no way to retract samples already sent to the speakers.
These are conditional paths. Easy actually gives Perfect through 45 ms
and Great through 85. Normal gives 38 and 72. Neither gives Good here.

For each voice use t = (n minus its start) / 48000 seconds, silent
before zero. Frequencies below are per-sample phase increments in Hz.
Use the archive's Voice::sample for the seeded noise and phase, Thumps
for the low part and Mixer::render for the filters and room.

* Shot, gain 0.55. High noise falls with a 10 ms time constant. The
  blip follows 1300 + 1200 exp(-t/0.015), with up to 5% variation,
  times 0.9 on the left. It falls away in strength with a 20 ms time
  constant. Last dry sample before frame 3840.
* Perfect, gain 0.7. Noise above 2 kHz decays with a 1 ms constant.
  Over 96 frames bring in the melody or chord note and three times
  its frequency at 60% strength. Decays are 160 and 70 ms.
* Great, gain 0.7. Softer noise, same rise, note with 100 ms decay
  and a half-strength sine at 500 + 700 exp(-t/0.03), 50 ms decay.
* Good, gain about 0.442. Filtered noise and a falling sine at
  300 + 600 exp(-t/0.05) with up to 5% variation. Decays 40 and 80 ms.
  It has no fixed chord pitch. Stops by frame 4800.
* Perfect and Great stop by frame 5760. All four fade over their
  last 1440 frames and can be shortened to a sixteenth. A centre
  hit can add a high glint at J. The 250 Hz high pass leaves a
  separate 1200-frame falling thump untouched. Shot and hit each
  have one. Small speakers may lose much of it. The filter and the
  10% hit room send can still sound at 300 ms. The song keeps going.
  The old hit ducked combo accents, with no general music dip.

So at zero a predicted crack can precede the click by at least 17 ms.
At 40 ms late the gap can exceed 57 ms. The new plain Perfect leaves
a softer pitched sound at B and puts the drum at J. No extra wait
on early or late presses. A predicted note may still be heard on a miss.
Check fast special surfaces and the click against the drum on device.

Run `bash tools/listen.sh /path/to/original` from the changed tree,
or pass the Git revision before the change. Outputs go in listen/.
The desktop bot polls at 90 Hz with 17 ms output delay. The human
uses 35 ms normal jitter limited to 120 ms and skips roughly one
in ten IDs. Actual misses vary. RMS includes silence. The clash count
flags pitches outside both the chord and lead at the target, including
passing tones. The overlap count uses a conservative 120 ms dry tail.
Neither measures masking or speaker response.

The command also writes 21 CSV files of stereo samples 0 through 14400.
They use the original mixer at beat 16 of Glasswork, a half-second
warm-up, a hand already aimed and zero poll lag. They force each grade,
including impossible ones, and expire prediction after the Easy window.
There is no bullseye. The CSV files are a reference for the old sound.
