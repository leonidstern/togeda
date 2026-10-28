# Arrangement View

The timeline of your song: tracks top to bottom, time left to right.

![Arrangement View](images/arrangement.png)

## The ruler

The ruler has three rows:

- **Sections** (top): named parts of the song such as Intro or Chorus.
  Double-click the strip to add or rename one; right-click a section to play
  or loop from it. The first nine are numbered: press **1** to **9** to jump
  to one.
- **Bar numbers**: drag up or down to zoom, sideways to scroll; double-click
  to fit the whole song. Drag on the bar numbers to set the loop.
- **Play strip** (bottom): click to play from there. The loop brace sits here;
  drag its ends. **L** loops the selected clips, or turns the loop on and off.

Tempo, time signature, loop start and length are fields in the toolbar: drag
them up or down, turn the scroll wheel over them, or click to type.

## Clips

- **Move**: drag a clip. Hold **Option** to copy it, **Shift** to drag without
  snapping. Arrow keys move the selected clips by one grid step.
- **Trim**: drag a clip's left or right edge.
- **Select several**: drag on empty space, or **Shift**-click.
- **Split**: **Cmd+E** at the playhead, or right-click **Split
  Here**. **Cmd+D** duplicates, **Delete** removes.
- **Fades**: drag the small squares at a clip's top corners. Drag the diamond
  up or down to bend the curve; double-click it to make it straight again.
- **Grid**: **Option+1** narrows it, **Option+2** widens it, **Option+4** turns Snap on
  or off. The Snap pop-up in the toolbar does the same.

Select a clip to see it in **Clip View** at the bottom (double-click it to
bring Clip View back when Track View is showing): name, gain, fades and
fade shape, and the warp settings ([Warping](05-warping.md)).

![Clip View](images/clip-view.png)

## Clip gain

The dashed line in Clip View is the clip's gain, as in Pro Tools. Use it to
even out a part before any plug-in, for example a loud word in a vocal.

- **Drag the line** up or down to change the whole clip. The **Gain** field
  does the same.
- **Click the line** to put a point on it, then **drag the point** to shape
  the line. The level goes straight from one point to the next, and stays
  where the first and last points are before and after them.
- **Double-click** a point, or **Option**-click it, to remove it. Right-click
  for **Add Gain Point** and **Remove All Gain Points**.

A clip with points shows its line on the timeline too, and its waveform
follows it. The points stay on the same sound when you trim, split or copy the
clip. **Save to Computer…** and DAW Project exports include the line.

## Tracks

- **Cmd+Option+T** adds an audio track. Drag a header to reorder;
  right-click a header to rename, color or delete the track.
- On each header: the track number turns the track on and off (mute), **S**
  solos it, and the two boxes set volume and pan (drag them or scroll over
  them, click to type, double-click or Option-click to reset). The thin bar is
  the level meter.
- **Option+=** and **Option+-** make all tracks taller or shorter.

## Takes

When a track has several takes, **U** shows them as lanes under the track.
Drag across a take to use it in each section you sweep over, or double-click a
take lane to use that take in the section under the pointer. A new section
keeps the take that was playing where you added it.

## Moving around

| | |
|---|---|
| Play or stop | **Space** |
| Go to the start | **Return** or **Home**, or click Stop again (or double-click it) |
| One bar back or forward | **,** and **.** |
| Go to section 1 to 9 | **1** to **9** |
| Zoom | **Cmd+scroll**, pinch, or **=** and **-** |
| Zoom to the selection, and back | **Z**, then **X** |
| Fit the song in the window | **W** |
| Grab the timeline | hold **Space** and drag, or drag with the middle button |

All of them are in [Keyboard shortcuts](09-shortcuts.md).

You can zoom in all the way to single samples. Past the sixteenths the
waveform becomes the curve the samples play, the ruler shows the song time
(minutes, seconds and milliseconds), and edits no longer snap to the grid.
That's handy for checking a click at a clip edge or the start of a fade.
