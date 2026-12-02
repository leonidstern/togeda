# Working together

**One project, everyone in it.** A band in different cities, a producer and
an artist, a mixer and a client: everyone works in the same project at the
same time. No files to send back and forth.

A new project in the Togeda app is yours alone, on your Mac. When you're
ready, choose **Share › Put Online and Share**. See
[Share](01-getting-started.md#share).

Then every change shows up for everyone as it happens, with each person's
name on their cursor and playhead. Two people can edit the same track at
once, and their edits merge. Offline for a while? Your changes wait on your
computer and go online when you're back. The info bar shows how many are
still to go.

![Ben moves the Bass clip on his screen; Anna sees his named cursor and the move as it happens](videos/together.mp4)

## Who can do what

**Give everyone the right access.** Each person has a role, and so does the
project link. Set them in **Share**. See [Share](01-getting-started.md#share).

| Role | Can |
|---|---|
| **Can listen** (link only) | Play the project, solo tracks, export, and map the **In every project** list to a MIDI controller |
| **Can comment** | All of the above, plus comment, reply and resolve |
| **Can edit** | Edit the project, invite people, and add an exported mix to Project Audio |
| **Owner** | All of the above, plus change roles, remove people, set the project link and **Make New Link** |

With **Can comment**, the edit commands are greyed and the info bar says **View only: you can comment on this project**.

**Can listen** is only for the project link. People you invite can comment
or edit. People outside the project review a version instead. See [Sending
for review](#sending-for-review).

## Shared and personal

**Check things your own way.** Everything you change in the project is
shared. A few things play only for you, so each person can check and
audition on their own:

- **Session View launching:** what you launch plays only for you.
- **Mono** and **Bypass** on Main.
- **Touch** and **Latch** automation modes. Others see the points you write.
- Your **picture offset** on a picture track.
- Your **MIDI mappings**. They follow you, not the project.
- Your **Places**, the folders on your computer.
- **Following** someone (below). It moves your playhead, not theirs.

Plug-ins play on the listener's own computer, through their own Togeda
app. See [The Togeda app](03-togeda-app.md#use-plug-ins).

### Undo with others

**Undo your edits, never theirs.** **Cmd+Z** undoes only your own edits. If
someone changed the same thing after you, their change stays, and the
message says so: "Undo Move Clip. Kept a newer change by Ben."

- Undo brings back what was selected before the step. A clip you deleted
  comes back selected. Redo brings back what was selected when you undid it.
- Each open project keeps its own undo history of the last 200 steps, in
  its own tab. Closing the project or quitting Togeda starts a new one.
- To go back further, or to undo everyone's edits, restore a version. See
  [Version history](#version-history).

The **Undo** tab of the History panel (**Option+H**) lists your steps in
this tab by name and time, newest on top. The blue **Now** line marks where
the project is. The grayed steps above it are the ones Redo can put back.

- Click a step to go back, or forward, to just after it.
- **Opened in this tab** undoes them all.
- Collaborators' newer changes are kept, as with Cmd+Z.
- A long jump plays out while you watch, with "Going back 37 steps: 12
  done" at the bottom of the window. **Esc** stops it where it is. You can
  edit again once it's done or stopped.

![Undo History](images/undo-history.png)

## Comments

**Talk right on the timeline.** Pin a comment to a moment, a range or a
clip, and everyone sees exactly what you mean.

![Ben comments on two bars of the Bass and names Anna](videos/comment.mp4)

The Comments panel has two tabs:

- **Chat** is every comment in the project, newest at the bottom, as in a
  chat app: the ones about the whole project and the pins on a clip, a
  track or some bars. A pin's message says where it is ("5.1.1 to 9.1.1 ·
  Bass"); click it to open the pin's card on the track. Type in the box at
  its foot and choose **Send**. In the Togeda app, **Ask Agent** sends it to
  the agent too. Yours sit on the right, everyone else's on the left. An
  answer quotes the message it answers (click the quote to go there), and
  your message gets a ✓ once someone answers it.
- **Notes** is one text for the whole project (see [Notes](#notes)).

**Pins sit on the track.** A comment on a track, a clip or a selection is a
dot with the author's initial at its start on that track, with a line to
its end for a range. Click it and its card opens right there, beside the
dot, where you reply. **✕** or Esc puts it away. A comment with no track has
its pin on the ruler. Its messages and replies show in the Chat too.

To pin a comment:

1. Choose the pin button beside the microphone in the Chat's box (**Pin a
   Comment…**).
2. Check where it goes in the box's pop-up. The spot shows on the timeline
   while you type.
3. Type the comment and choose **Comment**.

The pop-up offers:

- **Selection** or **Clip:** the range or clip you have selected. A comment
  on a clip moves with the clip.
- **Playhead:** the playhead's moment, on the selected track. Delete Time
  and Insert Silence move it with the project. When the tempo changes, it
  stays on its bar. With a picture, or on a Time track, it keeps its time
  instead, as sections do.
- **Whole Project:** a note that isn't about one place.

![New Comment box](images/new-comment.png)

**Point at exactly what you mean.** Right-click almost anything and choose
**Add Comment…** or **Ask Agent…**: notes in the piano roll, a track's
header, a plug-in, an automation lane, a clip slot or a scene, as well as
clips, a selection and the ruler. The New Comment box opens on that piece,
such as "2 notes, 5.1.1 to 5.3.1 · Bass" or "Pro-Q 3 · Vox". A comment on
notes follows the notes when you move them.

- **Ask Agent…** makes **Ask Agent** the box's main button in the Togeda
  app, so Return sends it to the agent (see [Ask an agent from a
  comment](03-togeda-app.md#togeda-on-your-mac)). In a browser it starts the
  comment with **@Claude**, for an agent that reads the project's comments.
- An agent reads what the comment points at, works on that piece and leaves
  the rest alone. It also sees what has changed since you wrote it, so it
  knows what you heard.

To put a comment straight on the timeline, press **C**, or choose **Pick a
Spot on the Timeline…** in the pop-up. With
[Logic keys](11-shortcuts.md#key-sets-pro-tools-live-or-logic)
press **Shift+C**, because C is Cycle there. Then click a moment, or drag
across a range such as bars 12 to 15. A range shows as a band on the ruler.
**Comment on Whole Project** is there too.

Everyone who can comment can also:

- **Reply** to a comment.
- Type **@** to name someone in the project. The comment shows **Mentions
  You** for them.
- **Resolve** it when it's done.

![Comments](images/comments.png)

**Never miss a comment.** **Chat** at the right of the info bar says how many
messages are new ("Chat · 2 new"), and a **New** line in the Chat sits over the first message
you haven't read. Opening the Chat reads them. **Mark All Read** in the panel's **⋯** menu clears them all.
Togeda remembers this for your account, on any computer. Togeda doesn't
send emails about comments yet.

**See the whole conversation.** The Chat shows everything, from everyone,
reviewers included. Resolved comments stay in the Chat, marked
Resolved. **Copy Link** in a pin's card copies a link that opens the project
at that comment.

With a picture, **Pin** in the picture window comments on a spot of the
frame. See [Pins on the picture](04-picture.md#pins-on-the-picture).

### Chat on one track

**Talk about the Bass, right on the Bass.** Every track header has a chat
button beside its name, with the number of messages on that track (blue when
one is new to you). Click it, or choose **Show Chat for Bass** in the
header's right-click menu, and the Chat shows only the Bass: its comments,
pins and asks. A message you write there goes on the Bass, and **Ask Claude
about Bass** asks the agent about that track. The picture track's header has
the same button for its frame pins. Click **×** on the **Only Bass** line to
see the whole project again.

### Go from comment to comment

**Work through the notes one by one.** An open comment has **‹ Previous**
and **Next ›**, and shows where it is in the list ("2/14"). From
anywhere, press **Control+Option+.** and **Control+Option+,** (on Windows,
Ctrl+Alt+. and Ctrl+Alt+,). **Go to Next Comment** and **Go to Previous
Comment** in the panel's **···** menu do the same.

Each one goes to the comment, selects its bars on its track or its clip, and
opens its card. Press **Space** to hear what it's about. They step through
the pins in timeline order, skipping resolved ones.

### Notes

**Keep the project's notes in one place.** The **Notes** tab beside
**Comments** holds one text for the whole project: lyrics, credits, the mic
list, delivery specs, to-dos.

- Everyone sees it as it's typed, and two people can write at once.
- People who can edit write in it. Everyone else reads it, and can select and copy it.
- Paste keeps the text's lines. **Select All** and **Copy** take every line.
- A Stems export puts it in `Session info.txt`.
- Typing here isn't a step of the project's Undo.

![The Notes tab in the Comments panel](images/notes-tab.png)

### Follow someone

**See what they see.** Click a person's picture in the toolbar and choose
**Follow Ben**. When Ben plays, stops or jumps, your playhead does the same.
While he's stopped, you see what he sees. You hear the project on your own
computer, with your own solo and plug-ins.

The info bar says **Following Ben**, with **Stop Following**. Your own
Space or Stop ends it too. **Go to Ben's Playhead** moves your playhead to
his, once.

### On a phone

**Catch up from anywhere.** On a phone, or any window under 700 pixels
wide, the project opens with a lighter bar: Play, the position,
**Comments**, **History** and **More** (Share, Export and Import).

- The timeline shows the track names.
- Comments and History open over it at full width. **✕** closes them.
- People who can listen or comment see positions in minutes and seconds.
  Click the position to switch to bars.

Reviewers outside the project get a review link with its own phone layout.
See [What a reviewer sees](#what-a-reviewer-sees).

![Comments on a phone](images/phone-comments.png)

### Voice notes

**Hum it, don't type it.** Sometimes it's quicker to hum the line or say
"more like this". The microphone, in the New Comment box and next to
**Reply**, records a voice note of up to a minute.

The project keeps playing while you record, so you can talk or hum along.
In the Togeda app, the app records the note and macOS asks once; use
headphones, as there is no echo cancellation. In a browser, the browser's
echo cancellation keeps the speakers out of the note as well as it can, and
it asks to use the microphone the first time.

To record a voice note:

1. Choose the microphone beside the comment's buttons and speak.
2. Choose **Stop**. A minute ends it on its own.
3. Play it back, choose the microphone again to record again, or remove it with **✕**.

A line of text is optional.

If you click away while a note is recording, Togeda asks first:

- **Stop Recording** keeps the note in the comment, ready to send.
- **Throw Away** drops it and goes where you clicked.
- **Keep Recording**, or Esc, goes back to it.

A reviewer's phone asks the same.

![Clicking away while a voice note records](images/voice-leave.png)

![A voice note before it's sent](images/voice-take.png)

In the comment, the note shows under the text with its length. Playing it
stops the project, and the line fills in blue as it plays. The exports
and `Session info.txt` show a note as "(voice note 0:12)", or "Voice note,
0:12" when it has no text. The spreadsheet has a **Voice Note** column.

![A voice note in a comment and a reply](images/voice-notes.png)

### Export comments

**Take the notes into your DAW.** The panel's **⋯** menu exports the
open comments:

- **Markers for Pro Tools, Cubase or Logic (.mid):** a MIDI file with one
  marker per comment, at the project's tempo, starting at bar 1. Import it
  at the start of your session, and the markers land on its marker track.
  In Pro Tools they become memory locations. With a picture, the file also
  carries the project's start timecode, such as 00:59:58:00. Logic and
  Cubase place it there. In Pro Tools, import it with **Spot** at that
  timecode. The message after the export shows which.
- **Spreadsheet (.csv):** every comment with its bars, time, track, author,
  voice note length and replies. With a picture, it has each
  comment's start and end timecode too, and a pin's box on the picture
  (**Picture X**, **Y**, **Width**, **Height**).

Every stems export also lists the open comments in `Session info.txt`.

## The Plan

**Say what the song should do. Claude writes it.** The Plan row under the
ruler holds what you want, in your own words: how each section should feel,
what changes where, and how the song rises and falls. Claude reads it
before every ask and keeps to it, and after each bounce it shows you where
the mix did what you planned and where it didn't.

![The Plan row](images/plan-row.png)

To show the Plan row, choose **View › Show Plan**. It shows by itself once a
project has a plan. Everything in it starts on a section's phrase lines.

- **Vibe words:** double-click a section's name in the row and type a few
  words, such as "dark, dry, close". They show in purple beside it.
- **What changes where:** double-click on a phrase line and write it, such as
  "hats in". Hold Shift to put it on that very bar, such as a fill on bar 16.
  Each one is a small pin; its words show beside it when they fit
  before the next pin, and a click on the pin opens them. After a check, a
  change the mix didn't make turns orange and says **not heard**.
- **Tension:** one line from calm to intense. Drag a point up or down, or
  sideways onto another phrase line. Hold Shift for fine steps or any bar.
  Double-click adds a point and Option-click removes one. After Claude checks
  a bounce, a dashed line shows what the mix did, until your next edit.

**Ask about exactly those bars.** Drag across the row to select bars, then
right-click.

![The Plan row's menu](images/plan-menu.png)

- **Ask Claude about Bars…** opens a line where you type what you want
  there, under what the plan already says for those bars.
  In the Togeda app the ask goes straight to Claude. While Claude works, the
  bars glow in its color and show where the edit will land. In a browser,
  the ask is a comment for **@Claude**.
- **Lock Bars… from Claude** keeps Claude out of those bars. They're shaded
  down every track, with a padlock above the ruler. Claude's edits there are
  refused, and only you unlock them.

![Ask Claude about bars](images/plan-ask.png)

**Teach it your words.** "Dark" or "more energy" means something different to
everyone, so show Claude what it means to you.

- In **Notes**, write a line that says **Words**, then one word a line, such
  as "dark: low end up, nothing bright over 8 kHz".
- **Keep** and **Revert** on Claude's edits teach it too. Togeda remembers the
  words you asked with, so "more energy" learns from what you kept.


**Get feedback from anyone.** A director, a client or an artist hears one
version and tells you what to change. They don't join the project and need
no account. Each reviewer gets their own link, with the picture and the
mix, and nothing else.

![Tom records a voice note on his phone; it arrives in Anna's Chat](videos/review.mp4)

![The Review tab in the Share window](images/review-invite.png)

To send a mix for review:

1. Choose **Share**, then **Review**.
2. Under **Mix**, choose **New Mix** to bounce Main as you hear it now. Or
   choose **One Already Sent** to add people to an earlier version, so they
   hear the same mix.
3. For a new mix, type a **Version name**, such as Final Mix.
4. Under **Reviewers**, type a name for each person, and an email if you
   like. **+ Add Reviewer** adds another. Togeda doesn't send mail yet, so
   you send the link yourself.
5. For a new mix, add a **Cover** if you like. **Choose Picture…** takes a
   JPEG or PNG and keeps its middle square. It shows on the reviewer's page
   and in the link's preview.
6. For a new mix, choose the **Comment times** (bars, minutes, or the
   picture's timecode) and how long the link works.
7. Choose **Make Mix and Send**, or **Add to v1**.

Togeda makes the mix with your plug-ins in the Togeda app, so send it from
there if tracks use plug-ins. It uploads a small AAC copy and saves the
project as a named version in History, such as "Review v1 · Final Mix".

- **Cancel** stops the mix, and nothing is sent.
- **Keep Working** closes the window. The toolbar shows the progress next
  to **Share**. Click it to open the Review tab.
- A new version keeps the last cover until you change it or choose
  **Remove**.
- Reviewers of the same version see each other's names and comments, and
  can reply to them.

If the project has a picture that isn't shared yet, the Review tab says so.
**Share Picture Copy…** shares it first. **Send Without Picture** sends the
mix alone.

![A version sent, with each reviewer's link](images/review-sent.png)

When the mix is ready, the people you just added are marked **New**, each
with **Copy Link**. Send each link yourself.

- The link names the project and version, such as
  `/r/night-drive-v2/<code>`. Pasted in a chat, it shows the mix's waveform
  with "For review", the length and the picture's start timecode.
- Each version sent is listed with its reviewers: whether and when they
  opened it, and how many comments they left.
- **Add Reviewer to v1** adds someone to that version.
- The **On/Off** switch ends one person's link, or brings it back. A page
  they have open stops within a minute and asks them to get a new link.
  Sound they already loaded can play for up to an hour.
- **Send New Version…** opens the form again.

### What a reviewer sees

**A page made for listening.** A review link opens a light review page on
any computer, with or without a picture: the project's name and version, one
big waveform with the comment pins, and the comments beside it. A project
with no picture also shows its cover.

- The project's sections (Intro, Verse, Chorus…) are named under the
  waveform, and the toolbar names the one playing.
- Every comment says where it is, such as "13.1 · Chorus".
- **Space** plays and stops, **C** comments at the playhead, and a click on
  the waveform moves there.

![A music review on a computer](images/review-song.png)

With a picture, the video plays above the waveform, in step with your mix.
Reviewers click **Pin** and then a point on the frame, or drag a box, to
comment on exactly that spot. Other people's pins show on their own frame.
The tracks, their names, plug-ins, History, Export and every edit stay
hidden. Reviewers never open the editor.

To comment, reviewers press **C** or choose **+ Comment**, at the moment
they're hearing. Reviewers only comment. There's no Approve button, so a
happy reviewer says so in a comment.

Reviewers can leave [voice notes](#voice-notes) too, with **Record** in the
comment box and next to **Reply**. They need no account for it.

**Works on a phone.** On a phone or tablet the same link opens a
stacked layout: the cover and picture on top, the mix as a scrub bar with the
comment pins and sections, the comments below, and the play button at the
bottom. **Record** sits next to **Comment** and **Reply**. Tap a comment to
open its thread.

![A review on a phone](images/review-phone.png)

### Their comments in your project

**Feedback lands where you work.** Reviewer comments show in your
**Comments** panel with the others. Each is marked with the version and the
section, such as "Review v1 · Chorus", and pinned at its time.

- When you reply, the reviewer sees your reply. A reply can be a voice
  note, and theirs play in the panel like your team's.
- **Resolve** marks it done for them too.
- Your team's own comments never show to reviewers.
- Reviewers of one version don't see comments on another.

![Reviewer comments in the Comments panel](images/review-team.png)

## Sending an album for review

**Send the whole record on one link.** An album plays the mixes of several
projects in order, as songs. The artist or label comments on each song and
on the whole album.

To send an album for review:

1. In the browser panel's **Projects**, choose **New Album…** under
   **Albums**. The open project goes in first.
2. Add the other projects from each project's menu, such as **Add to Night
   Drive EP**. Open the album to see its projects. Each one's menu has
   **Move Up**, **Move Down** and **Remove from Album**. A project can be
   on more than one album.
3. In the album's menu, choose **Send Album for Review…**. In a project on
   an album, **Share › Review** (or **File › Send for Review…**) offers it
   too, beside **This Project**. Each project plays the newest mix sent
   from it. Pick another in its menu. Nothing bounces again. In the Togeda
   app, a project that's only on your Mac can go on an album too. Only its
   mixes go up. See [Togeda on your Mac](03-togeda-app.md#togeda-on-your-mac).
4. A project with no mix yet shows **Send Mix…**. It opens that project's
   **Share › Review** to make one for the album, with no reviewers of its
   own. When it's made, **‹ Back to Night Drive EP** brings you back.
5. Set the gap after each song (no gap runs one song into the next), a
   cover, the reviewers and how long the links work.
6. Choose **Send Album**. While a project still has no mix, the button says
   **Send 3 of 4**, and that project is left out.

![Send Album for Review](images/album-send.png)

![Anna sends the Night Drive EP album to Priya: one link for both projects' mixes, in order](videos/album.mp4)

**Bring someone onto every song.** **Invite People…** in the album's menu
invites one email as **Can edit** or **Can comment** to every project on the
album now, each with its own **Copy Link**. Projects you add to the album
later aren't shared this way. Each project's **Share** still lists and
changes who's in it.

![Invite People to an album](images/album-invite.png)

Each reviewer gets one link, such as `/a/night-drive-ep/<code>`. On a
computer, it opens with the songs on the left and the song page beside
them. The album plays straight through, with the gaps you set.

- **Comments on a moment** go on the song. They land in that song's project,
  like any reviewer comment, marked with the album's name.
- **Album Comments** are about the whole album: the running order, or one
  song quieter than the rest. They come back to the album's **Send Album
  for Review…** window, where you reply or choose **Mark Done**.

![An album on a computer](images/album-page.png)

On a phone, the link opens the list of songs. A song opens full screen, with
**‹ Night Drive EP** to go back.

![An album on a phone](images/album-phone.png)

The **Send Album for Review…** window lists every album sent, with each
person's **Copy Link**, opens and **On/Off** switch, as for a project's
review.

## Version history

**Go back to any point.** Togeda saves versions as you work. **Option+H**
opens the History panel, and its **Versions** tab lists them. People who
can only listen or comment see just this list.

- A version is saved two minutes after people stop editing, with who
  edited and when.
- **Save Version…** saves a named version now. In the Togeda app it also
  makes the version's mix and uploads it, so everyone can listen to it in a
  browser. The toolbar shows how far it is.
- **Preview** opens an older version read-only, at the spot that was
  playing, so you can compare two versions at the same moment. **Back to
  Current** returns.
- **Restore This Version** brings it back for everyone.

![Ben deleted the Keys; Anna restores the version saved before](videos/history.mp4)

Named versions are kept as long as the project exists. Automatic versions
from the last 30 days are all kept. Before that, the last one of each day
stays.

A version's **···** menu has **Rename…** and **Delete Version…**, for
people who can edit. An automatic version you rename counts as named, so
it's kept. A deleted version is gone for everyone, and the project itself
doesn't change. A version a review was sent from can't be deleted, because
reviewers listen to it.

A project only on your Mac keeps the newest 50 automatic versions and every
named one in its `.togeda` file, so a copy on another Mac sees the same list
([Alternatives and versions](03-togeda-app.md#alternatives-and-versions)).

![A version's menu: Bring Back Tracks…, Rename… and Delete Version…](images/version-menu.png)

### Bring back tracks from a version

**Get back just what you lost.** Say someone deleted the Keys yesterday, and
you've worked all day since. **Restore This Version** would bring back the
Keys, but throw away the day's work. **Bring Back Tracks…** brings back only
the tracks you pick.

To bring back tracks:

1. Choose **Bring Back Tracks…** in a version's **···** menu, or in the
   **Preview** banner. It lists the version's tracks and what happened to
   each since: **deleted since**, **changed since** or **same as now**. The
   deleted ones are ticked.
2. Tick the tracks you want.
3. Choose **Bring Back**.

They come back as they were then, with their clips, takes, plug-ins and
settings, sends and automation, as one **Cmd+Z**. The rest of the project
stays as it is. A track that's still here comes back as a second track next
to it, named after the version, such as "Bass (Mix v3)", so you can compare
the two.

![Bring Back Tracks from “Mix v3”: the Keys were deleted since](images/bring-back.png)

## Tracks from another project

**Move tracks between projects.** Bring in the drums from last week's
session, or hand someone just the tracks they need.

**Import Tracks…** (**Option+Shift+I**, Pro Tools' Import Session Data key)
brings tracks in from another project you're in.

1. Press **Option+Shift+I** and pick the project. Or right-click a project
   in **Projects** and choose **Import Tracks…**.
2. Tick the tracks you want.
3. Choose where they go: **At Their Time** (where they are in the other
   project) or **At the Insert Line**.

They come in as new tracks with their clips, takes, fades, clip gain,
plug-ins and settings, and automation, as one **Cmd+Z**. Nothing uploads
again: the audio is already on Togeda. A send goes to the return with the
same name here. If there's none, Togeda copies the return from the other
project, while there's room (4 at most).

![Import Tracks from “Night Drive”, at their time](images/import-tracks.png)

**Save as New Project…**, in a track header's right-click menu, makes a new
project from the selected tracks, with the returns they send to.

- With a range selected, **Only bars 33 to 49 (the selection)** keeps only
  that time.
- Comments stay behind unless you tick **Bring their comments**.
- The new project is yours and opens right away, with the same tempo,
  signature and markers. Invite who you like.

![Anna saves the Drums and Bass as a new project of their own, and it opens with only those two tracks](videos/tracks.mp4)

![New Project from 2 Tracks](images/save-as-project.png)

**In the Togeda app,** both are in the **File** menu. **Import Tracks…** asks
for a project folder or `.togeda` on your Mac, and copies the audio into this
project's folder. **Save as New Project…** takes the selected tracks (every
track when none is selected) and makes a new project folder in your Togeda
folder, with its own copy of the audio. Open it with **File › Open…**.

## Project Audio and folders

**Every file, in one list.** The **Project Audio** section of the browser
lists every file in the project, for everyone.

- **New Folder…** makes a folder. Drag files into it.
- **Show Unused Only** finds files no clip uses.
- **Delete from Project** removes a file for everyone. Undo brings it back.

While audio you added is uploading, the info bar says so, such as
**Uploading 2 files, 40%**. The others can't hear those files yet, and
closing the tab asks first. While the project's audio is still coming in,
the info bar says how much has arrived and who the rest waits for, such as
**Loading audio: 12 of 40 files, 3 waiting for Ben**.

### Quick copies

**Hear it now, in full quality soon.** In a shared project, a small quick
copy of each file often arrives before its original, so you can play the
project sooner. You always know which one you hear:

- A clip that plays a quick copy says **Quick copy** at the right end of
  its name bar. The words go away when the original is in.
- The info bar counts them, such as **Quick copies: 3 files**, with an
  amber dot.
- Exports and prints wait for the originals. **Export**, **Commit Track**,
  **Render with Plug-in**, **Consolidate** and **Save to Computer** say when
  a file is still a quick copy. **When Ready** (the default) waits for the
  originals, then runs by itself. **With Quick Copies** goes ahead now, and
  `Session info.txt` names the files that were quick copies.

![A clip playing its quick copy, and the count in the info bar](images/quick-copy.png)

## My Library and Places

**Your sounds, in every project.**

- **My Library** holds audio from all your projects. A file from there needs
  no upload. Its clip is on the track the moment you drop it, and fills in
  as the audio arrives.
- **Places** shows folders on your computer. Choose **Add Folder…**. In a
  browser, Chrome and Edge open folders themselves; in Safari and Firefox,
  use [the Togeda app](03-togeda-app.md). Only you see your Places. A file you drag
  from Places into the project is uploaded, so everyone in the project can
  hear it. The file in your folder stays as it is.
- **Save to Computer…** on a file or clip saves it as a WAV. In the Togeda
  app it goes into the project's **Bounced Files**, and the Finder shows it.

## Projects

The **Projects** section at the top of the browser lists your projects, the
ones shared with you, and the Trash. See [Your
projects](01-getting-started.md#your-projects).

## Jams from the Session app

**Jam on your phone, finish in Togeda.** The host of a jam room in the
**Session** app on iPhone or iPad can choose **Connect with Togeda** and
pick a Togeda project. The jam is recorded with one clip per player and
lands in the project's **Recordings** section. Everyone in the room gets a
link to view and export it. The owner can make them editors from **Share**.
