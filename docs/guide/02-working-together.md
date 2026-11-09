# Working together

Togeda is a DAW built for several people in one project at once: a band writing
from different cities, a producer and an artist, a mixer and a client. There
is no session to send back and forth: everyone with access works on the same
project, live.

In the Togeda app on a Mac, a project starts on your computer and only you
work in it. **Share › Put Online and Share** puts it online, and from then
on everyone you invite works in it with you (see
[Share](01-getting-started.md#share)).

Changes appear for everyone as they happen, with each person's name on their
cursor and playhead. Edits merge, so two people can work on the same project,
even on the same track. If you go offline, your changes wait on your
computer and are sent when you are back; the info bar says how many are
still unsaved.

![Ben moves the Bass clip on his screen; Anna sees his named cursor and the move as it happens](videos/together.mp4)

## Who can do what

Each person, and the share link, has a role. Set it in **Share** (see
[Getting started](01-getting-started.md#share)).

| Role | Can |
|---|---|
| **Can listen** (link only) | Play the project, solo tracks, export, and map the **In every project** list to a MIDI controller |
| **Can comment** | All of the above, plus comment, reply and resolve |
| **Can edit** | Edit the project, invite people, and add an exported mix to Project Audio |
| **Owner** | All of the above, plus change roles, remove people, set the project link and **Make New Link** |

**Can listen** is only for the project link: people you invite can comment
or edit. People outside the project review a version instead; see [Sending
for review](#sending-for-review).

## Shared and personal

What you change in the project is shared. Some things play only for you, so each
person can check and audition on their own:

- **Session View launching**: what you launch plays in your browser only.
- **Mono** and **Bypass** on Main.
- **Touch** and **Latch** automation modes. Others see the points you write.
- Your **picture offset** on a picture track.
- Your **MIDI mappings**, which follow you, not the project.
- Your **Places**, the folders on your computer.
- **Following** someone (below): it moves your playhead, not theirs.

Plug-ins run on the computer of the person listening, through their own
Togeda Bridge; see [Togeda Bridge](03-togeda-bridge.md#use-plug-ins).

### Undo with others

**Cmd+Z** undoes only your own edits, never someone else's. If someone changed
the same thing after you (moved the clip you moved, turned the same fader),
their change stays, and the message says so: "Undo Move Clip. Kept a newer
change by Ben." Undo also brings back what was selected before the step (the
clip you deleted comes back selected), and Redo what was selected when you
undid it. Each browser tab keeps its own undo history, the
last 200 steps; a reload or another project starts a new one. To go back
further, or to undo everyone's edits, restore a version (see
[Version history](#version-history)).

The **Undo** tab of the History panel (**Option+H**) lists your steps in
this tab by name and time, newest on top. The blue **Now** line marks where the project is; the grayed steps above it are the
ones Redo can put back. Click a step to go back, or forward, to just after
it; **Opened in this tab** undoes them all. Collaborators' newer changes are
kept, as with Cmd+Z. A long jump runs while you watch the project change, with
"Going back 37 steps: 12 done" at the bottom of the window; **Esc** stops it
where it is. You can't edit until it's done or stopped.

![Undo History](images/undo-history.png)

## Comments

![Ben comments on two bars of the Bass and names Anna](videos/comment.mp4)

**New Comment…** at the foot of the Comments panel opens a small box there.
Its pop-up says where the comment will go, and the spot shows on the
timeline while you type:

- **Selection** or **Clip**: the range or the clip you have selected. A
  comment on a clip moves with the clip.
- **Playhead**: the moment the playhead is at, on the selected track.
  Delete Time and Insert Silence move it with the project. When the tempo
  changes it stays on its bar, unless the project has a picture or the track
  is a Time track: then it keeps its time, as sections do.
- **Whole Project**: a note that isn't about one place.

Type the comment and choose **Comment**.

![New Comment box](images/new-comment.png)

To put a comment straight on the timeline, press **C** (or choose **Pick a
Spot on the Timeline…** in the pop-up). With
[Logic keys](11-shortcuts.md#key-sets-pro-tools-live-logic-cubase-studio-one-or-reaper) it's **Shift+C**,
because C is Cycle there. Then **click** a moment, or **drag**
across a range such as "bars 12 to 15". A range shows as a band on the
ruler. While placing, **Comment on Whole Project** is there too.

People can reply, give a comment a 👍, and **Resolve** it. The 👍 shows
who gave it as their avatars; open the thread to see their names. Type **@** to
name someone in the project: pick them from the list, and the comment shows
**Mentions You** for them. Anyone who can comment can do all of this,
without being able to edit.

![Comments](images/comments.png)

### Go from comment to comment

An open comment has **‹ Previous** and **Next ›**, with where it is in the
list ("2 of 14"). **Control+Option+.** and **Control+Option+,** do the same
from anywhere (on Windows, Ctrl+Alt+. and Ctrl+Alt+,), and so do **Go to Next
Comment** and **Go to Previous Comment** in the Comments panel's **···** menu.
Each one goes to the comment, selects its bars on its track (or its clip),
and opens it, so **Space** plays what it is about. They step through the
comments the panel shows, so resolved ones are skipped and **From** or
**Find** narrow the walk.

### Notes

The **Notes** tab beside **Comments** holds one text for the whole project:
lyrics, credits, the mic list, delivery specs, to-dos. Everyone sees it as it
is typed, and two people can write in it at once. People who can edit the
project write in it; everyone else reads it. A Stems export puts it in
`Session info.txt`. Typing here isn't a step of the project's Undo.

![The Notes tab in the Comments panel](images/notes-tab.png)

### Follow someone

Click a person's picture in the toolbar and choose **Follow Ben**: when Ben
plays, stops or jumps, your playhead does the same, and while he's stopped
you see what he sees. You hear the project on your own computer, with your own
solo and plug-ins. The info bar says **Following Ben** with **Stop
Following**; your own Space or Stop also stops it. **Go to Ben's Playhead**
puts your playhead where he is playing, once.

### On a phone

On a phone (a window under 700 pixels wide) the project opens with a lighter
bar: Play, the position, **Comments**, **History** and **More**
(Share, Export and Import). The timeline shows the track names, and Comments and
History open over it at full width; **✕** closes them. People who
can listen or comment see positions as minutes and seconds instead of bars;
click the position to switch. Reviewers outside the project get a review
link, which has its own phone layout (see [What a reviewer
sees](#what-a-reviewer-sees)).

![Comments on a phone](images/phone-comments.png)

### Voice notes

Sometimes it's quicker to hum the line or say "more like this". **Record**
in the New Comment box (and next to **Reply**) records a voice note of up to
a minute. The project keeps playing, so you can talk or hum along; the
browser's echo cancellation keeps the speakers out of the note as well as it
can, and headphones keep it out entirely. The first time, the browser asks
to use the microphone.

**Stop** ends the note (a minute ends it on its own). Play it back, choose
**Record Again**, or remove it with **✕**. A line of text is optional.

If you click away while a note is recording (another comment, a pin, the
timeline, New Comment, or closing the panel), Togeda asks first. **Stop
Recording** keeps the note in the comment so you can send it, **Throw Away**
drops it and goes where you clicked, and **Keep Recording** (or Esc) goes
back to it. A reviewer's phone asks the same.

![Clicking away while a voice note records](images/voice-leave.png)

![A voice note before it's sent](images/voice-take.png)

In the comment, the note shows under the text with its length. Playing it
stops the project, and the line fills in blue as it plays. Find, the exports
and **Session info.txt** read a note as "(voice note 0:12)", or "Voice note,
0:12" when it has no text, and the spreadsheet has a **Voice Note** column.

![A voice note in a comment and a reply](images/voice-notes.png)

Comments you haven't read show **New**, and the Comments button shows how
many threads have something new. Opening a thread reads it; **Mark All
Read** in the panel's **⋯** menu clears them all. Togeda remembers this for your account, on any
computer. Togeda doesn't send emails about comments yet.

**Find** at the top of the panel lists only the comments with those words
(in the comment, its replies or the author's name) and marks the words.
**✕** in the field or Esc clears it. The row
under it chooses what the panel shows: **Open**, **New**, **Mine** (yours,
and the ones that name you) or **Resolved**, from everyone or one person. **Copy Link** in an open thread copies a link that opens the
project at that comment.

### Export comments

The panel's **⋯** menu exports the comments the panel shows:

- **Markers for Pro Tools, Cubase or Logic (.mid)**: a MIDI file with one
  marker per comment, at the project's tempo, starting at bar 1. Import it in
  your DAW at the start of the project, and the markers land on its marker
  track (in Pro Tools, as memory locations). With a picture, the file also
  carries the project's start timecode (an SMPTE offset, such as 00:59:58:00):
  Logic and Cubase place it there, and in Pro Tools you import it with
  **Spot** at that timecode, which the message after the export shows.
- **Spreadsheet (.csv)**: every comment with its bars, time, track, author,
  voice note length, replies and likes. With a picture it has the start and
  end timecode of each comment too.

Open comments are also listed in **Session info.txt** in every stems export.

## Sending for review

When a director, a client or an artist needs to hear a version and say what
to change, send it from the **Review** tab in **Share**. They don't join the
project and need no account: each reviewer gets their own link to one
version, with the picture and the mix, and nothing else.

![Tom records a voice note on his phone; it arrives in Anna's Reviewers tab](videos/review.mp4)

![The Review tab in the Share window](images/review-invite.png)

1. Choose **Share**, then **Review**.
2. **Mix**: **New Mix** bounces Main as you hear it now. **One Already
   Sent** adds people to a version you sent before, so they hear the same
   mix.
3. For a new mix, a **Version name** such as Final Mix.
4. **Reviewers**: a name for each, and an email if you like (Togeda doesn't
   send mail yet, so you send the link yourself). **+ Add Reviewer** adds
   another person to the same send. Reviewers of the same version see each
   other's names and comments, and can reply to them.
5. For a new mix, a **Cover** if you like: **Choose Picture…** takes a JPEG
   or PNG and keeps its middle square. It shows on the reviewer's page and in
   the link's preview. A new version keeps the last version's cover until
   you change it or choose **Remove**.
6. For a new mix, the **Comment times** (bars, minutes, or the picture's
   timecode) and how long the link works.
7. Choose **Make Mix and Send** (or **Add to v1**). Togeda makes the mix
   with your plug-ins through Togeda Bridge (connect it first if tracks use
   plug-ins), uploads a small AAC copy and saves the project as a named
   version, "Review v1 · Final Mix", in History.

While the mix is made, **Cancel** stops it and nothing is sent. **Keep
Working** closes the window: the toolbar shows the progress next to
**Share** (click it to open the Review tab), and Share has the links when
it's done.

If the project has a picture that isn't shared, the Review tab says so:
**Share Picture Copy…** shares it first, or **Send Without Picture** sends
the mix alone.

![A version sent, with each reviewer's link](images/review-sent.png)

When it's done, the Review tab says the version is ready to send: Togeda
doesn't email reviewers yet, so you send each link yourself. The people you
just added are marked **New**, with **Copy Link**. A reviewer's link names
the project and version (`/r/night-drive-v2/<code>`), and pasted in a chat it
shows the mix's waveform with "For review", the length and the picture's
start timecode. Every version
sent is listed with its reviewers: whether and when they opened it, and how
many comments they left. **Add Reviewer to v1** adds someone to that
version, and the **On/Off** switch ends one person's link or brings it
back. A page they have open stops within a minute and tells them to ask you
for a new link; the sound they already loaded can play for up to an hour. **Send New Version…** opens the
form again.

### What a reviewer sees

A project with no picture opens as a music page: the cover, the project's name
and version, one big waveform with the comment pins, and the comments
beside it. The project's sections (Intro, Verse, Chorus…) are named under the
waveform, the toolbar names the one playing, and every comment says where
it is ("13.1 · Chorus"). **Space** plays and stops, **C** comments at the
playhead, and a click on the waveform moves there.

![A music review on a computer](images/review-song.png)

With a picture, the link opens the project page in review mode: the picture
track, one **Mix v1** track with your mix, the ruler and the comments. The
tracks, their names, plug-ins, History, Export and every edit stay hidden.
On a computer the mix lines up with the picture to the sample in every
browser.

![The project page in review mode](images/review-mode.png)

They press **C** (or **+ Comment**, or right-click and **Comment Here**) and
click the mix to comment at that time. Reviewers only comment: there's no
Approve button, so a reviewer who's happy says so in a comment.

Reviewers can leave [voice notes](#voice-notes) too: **Record** in the
comment box (and next to **Reply**) records up to a minute, with or without
a line of text. They need no account for it; the note goes with their
comment like a typed one.

On a phone or tablet the same link opens a lighter layout: the cover and
the picture on top, the mix as a scrub bar with the comment pins and the
sections under it, the comments under that and the play button at the
bottom. **Record** sits next to **Comment** and **Reply**
there too, and voice notes play under the name. Double-tap a comment (or tap its 👍) to give it a
thumbs up, shown on the message with the avatars of who gave it, as in a
chat app. Open the thread, or press and hold the 👍, to see their names.

![A review on a phone](images/review-phone.png)

### Their comments in your project

Reviewer comments show in your **Comments** panel with the others, marked
with the version and the section ("Review v1 · Chorus"), and pinned on the ruler at their time in the
mix. Choose **Reviewers** in the panel's Show menu to see only them. When you
reply, the reviewer sees your reply; a reply can be a voice note, and theirs
play in the panel like your team's. **Resolve** marks it done for them too. Your team's own
comments never show to reviewers. Reviewers of the same version see each
other's comments; reviewers of one version don't see comments on another.

![Reviewer comments in the Comments panel](images/review-team.png)

## Sending an album for review

An album sends the mixes of several projects on one link: the artist or label
hears them in order as songs and comments on each one and on the whole album.

1. In the browser panel's **Projects**, choose **New Album…** under
   **Albums**. The project open now goes in first.
2. Add the other projects from each project's menu (**Add to Night Drive EP**).
   Open the album to see its projects; each one's menu has **Move Up**, **Move
   Down** and **Remove from Album**. A project can be on more than one album.
3. In the album's menu, choose **Send Album for Review…**. In a project on
   an album, **Share › Review** (or **File › Send for Review…**) also offers
   it beside **This Project**. Each project plays the newest mix sent from
   it (pick another in its menu); nothing bounces again.
4. A project with no mix yet shows **Send Mix…**. It opens that project's
   **Share › Review** to make one for the album, with no reviewers of its
   own (the album's hear it); when it's made, **‹ Back to Night Drive EP**
   brings you back.
5. Set the gap after each one (no gap runs one song into the next), a cover,
   the reviewers and how long the links work, then **Send Album** (**Send 3
   of 4** while one still has no mix: it's left out).

![Send Album for Review](images/album-send.png)

![Anna sends the Night Drive EP album to Priya: one link for both projects' mixes, in order](videos/album.mp4)

To work on the album's projects with someone, choose **Invite People…** in
the album's menu: one email and **Can edit** or **Can comment** invites them
to every project on the album now, each with its own **Copy Link**. Projects
you add to the album later aren't shared by it, and each project's **Share**
still lists and changes who's in it.

![Invite People to an album](images/album-invite.png)

Each reviewer gets one link, `/a/night-drive-ep/<code>`. On a computer it
opens with the songs on the left and the song page beside them; the album
plays straight through with the gaps you set. Comments on a moment go on the
song, so they land in that song's project like any reviewer comment, marked
with the album's name. **Album Comments** are about the whole album (the
running order, one song quieter than the rest): they come back to the
album's **Send Album for Review…** window, where you reply or **Mark Done**.

![An album on a computer](images/album-page.png)

On a phone the link opens the list of songs; a song opens full screen with
**‹ Night Drive EP** to go back.

![An album on a phone](images/album-phone.png)

The **Send Album for Review…** window lists every album sent with each person's
**Copy Link**, opens and **On/Off** switch, like a project's review.

## Version history

**Option+H** opens the History panel; its **Versions** tab lists the saved
versions (people who can only listen or comment see just this list). A version is saved two minutes after
people stop editing, with who edited and when. **Save Version…** saves a
named version now. **Preview** opens an older version read-only, at the
spot that was playing, so you can compare two versions at the same moment;
**Back to Current** returns there too. **Restore This Version** brings it
back for everyone.

![Ben deleted the Keys; Anna restores the version saved before](videos/history.mp4)

Named versions are kept for as long as the project exists. Automatic
versions from the last 30 days are all kept; before that, the last one of
each day stays.

A version's **···** menu has **Rename…** and **Delete Version…** (for people
who can edit). An automatic version you rename counts as named, so it is
kept. A deleted version is gone for everyone; the project itself doesn't change.
A version a review was sent from can't be deleted, because reviewers listen
to it.

![A version's menu: Bring Back Tracks…, Rename… and Delete Version…](images/version-menu.png)

### Bring back tracks from a version

When someone deleted the Keys yesterday and you've worked all day since,
**Restore This Version** would bring the Keys back but throw away the day's
work. **Bring Back Tracks…** in a version's **···** menu (or in the
**Preview** banner) lists that version's tracks and what happened to each
since: **deleted since**, **changed since** or **same as now**. The deleted
ones are ticked. Tick the ones you want and choose **Bring Back**: they come
back as they were then, with their clips, takes, plug-ins with their
settings, sends and automation, as one **Cmd+Z**. The rest of the project stays
as it is now. A track that's still here comes back as a second track next to
it, named after the version ("Bass (Mix v3)"), so you can compare the two.

![Bring Back Tracks from “Mix v3”: the Keys were deleted since](images/bring-back.png)

## Tracks from another project

**Import Tracks…** (**Option+Shift+I**, Pro Tools' Import Session Data key)
brings tracks in from another project you're in. The key asks which project;
right-clicking a project in the browser panel's **Projects** and choosing
**Import Tracks…** goes straight to its tracks. Tick the tracks you want and
choose where they go: **At Their Time** (where they are in the other
project) or **At the Insert Line**. They come in as new tracks with their
clips, takes, fades, clip gain, plug-ins with their settings and automation,
as one **Cmd+Z**, and nothing uploads again: the audio is already on
Togeda. A send goes to the return with the same name here, or to a new
return copied from the other project while there's room (4 at most).

![Import Tracks from “Night Drive”, at their time](images/import-tracks.png)

**Save as New Project…** in a track header's right-click menu makes a new
project from the selected tracks, with the returns they send to. With a
range selected, **Only bars 33 to 49 (the selection)** keeps only that time.
Comments stay behind unless you tick **Bring their comments**. The new
project is yours and opens right away, with the same tempo, signature and
markers; invite who you like.

![Anna saves the Drums and Bass as a new project of their own, and it opens with only those two tracks](videos/tracks.mp4)

![New Project from 2 Tracks](images/save-as-project.png)

## Project Audio and folders

The **Project Audio** section of the browser lists every file in the project,
for everyone. Make folders with **New Folder…** and drag files into them.
**Show Unused Only** finds files no clip uses.

While audio you added is still uploading, the info bar says so (**Uploading
2 files, 40%**): the others can't hear those files yet, and closing the tab
asks first. While the project's audio is still coming to your browser it says
how much has arrived and whom the rest waits for (**Loading audio: 12 of 40
files, 3 waiting for Ben**). Both lines go away when they're done. **Delete from Project**
removes one for everyone (Undo brings it back).

## My Library and Places

- **My Library** holds audio from all your projects. Adding a file from there
  needs no upload: its clip is on the track the moment you drop it, and fills
  in as the audio arrives.
- **Places** shows folders on your computer. Choose **Add Folder…**. Chrome
  and Edge open folders themselves; Safari and Firefox need [Togeda
  Bridge](03-togeda-bridge.md). Only you see your Places: collaborators,
  viewers and share-link users never see the folders or their files. A file
  you drag from Places into the project is uploaded, so everyone in the
  project can hear it. The file in your folder stays as it was.
- **Save to Computer…** on a file or clip saves it as a WAV.

## Projects

The **Projects** section at the top of the browser lists your projects, the
ones shared with you and the Trash; see [Getting
started](01-getting-started.md#your-projects).

## Jams from the Session app

The host of a jam room in the **Session** app on iPhone or iPad can choose
**Connect with Togeda** and pick a Togeda project. The jam is recorded with a
clip per player and lands in the project's **Recordings** section. Everyone
in the room gets a link to view and export it; the owner can make them
editors from **Share**.
