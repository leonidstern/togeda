# Working together

Togeda is built for several people in one project at once: a band writing
from different cities, a producer and an artist, a mixer and a client. There
is no session to send back and forth: everyone with access works on the same
song, live.

Changes appear for everyone as they happen, with each person's name on their
cursor and playhead. Edits merge, so two people can work on the same song,
even on the same track. If you go offline, your changes wait on your
computer and are sent when you are back; the info bar says how many are
still unsaved.

## Who can do what

Each person, and the share link, has a role. Set it in **Share** (see
[Getting started](01-getting-started.md#share)).

| Role | Can |
|---|---|
| **Can view** (link only) | Play the song, solo tracks, export, and map the **In every project** list to a MIDI controller |
| **Can comment** | All of the above, plus comment, reply and resolve |
| **Can edit** | Edit the song, invite people, and add an exported mix to Project Audio |
| **Owner** | All of the above, plus change roles, remove people, set link sharing and **Reset Link** |

**Can view** is only for the share link: people you invite can comment or
edit. **Can review** is for people outside the project; see [Sending for
review](#sending-for-review).

## Shared and personal

What you change in the song is shared. Some things play only for you, so each
person can check and audition on their own:

- **Session View launching**: what you launch plays in your browser only.
- **Mono** and **Bypass** on Main.
- **Touch** and **Latch** automation modes. Others see the points you write.
- Your **picture offset** on a picture track.
- Your **MIDI mappings**, which follow you, not the project.
- Your **Places**, the folders on your computer.

Plug-ins run on the computer of the person listening, through their own
Togeda Bridge; see [Togeda Bridge](03-togeda-bridge.md#use-plug-ins).

## Comments

Press **C** (or **+ Comment** in the Comments panel) and click on the
timeline to pin a comment to that moment and track. People can reply and
**Resolve** it. The panel filters by **Open**, **Resolved** and **Mine**.
Anyone who can comment can use it without being able to edit.

![Comments](images/comments.png)

## Sending for review

When a director, a client or an artist needs to hear a version and say what
to change, add them in **Share** with **Can review**. They don't join the
project and need no account: each reviewer gets their own link to one
version, with the picture and the mix, and nothing else.

![Inviting a reviewer in the Share window](images/review-invite.png)

1. Choose **Share**, then **Can review** in the role menu.
2. Type the reviewer's **Name**. The email is optional: Togeda doesn't send
   mail yet, so you send the link yourself.
3. **Version**: **A new mix of the project as it is now**, or a version you
   already sent, so several people hear the same mix.
4. For a new version: a **Name** for it (such as Final Mix), the **Times**
   comments show (bars, minutes, or the picture's timecode) and how long the
   link works.
5. **Must approve** gives them **Approve** and **Request Changes**. Without
   it they can only comment.
6. Choose **Invite**. For a new version, Togeda makes the mix as you hear it
   (with your plug-ins through Togeda Bridge, so connect it first if tracks
   use plug-ins), uploads a small AAC copy and saves the project as a named
   version, "Review v1 · Final Mix", in History.

The **Reviewers** list in the Share window shows each reviewer with
**Copy Link**, whether they opened it, and what they decided. **Turn Off**
ends one person's link; they're told to ask you for a new one. The toolbar
shows the latest version's approvals next to **Share**, such as "v1: 1 of 2
approved".

### What a reviewer sees

The reviewer's link opens the project page in review mode: the picture
track, one **Mix v1** track with your mix, the ruler and the comments. The
tracks, their names, plug-ins, History, Export and every edit stay hidden.
The mix lines up with the picture to the sample in every browser. A project
with no video shows only the mix.

![The project page in review mode](images/review-mode.png)

They press **C** (or **+ Comment**, or right-click and **Comment Here**) and
click the mix to comment at that time. **Request Changes** needs a comment of
theirs first, so you know what to change. **Change** lets them take back
what they chose.

On a phone the same link opens a lighter layout: the picture on top, the mix
as a scrub bar with the comment pins, the comments under it and the buttons
at the bottom.

![A review on a phone](images/review-phone.png)

### Their comments in your project

Reviewer comments show in your **Comments** panel with the others, marked
with the version ("Review v1"), and pinned on the ruler at their time in the
mix. The **Reviewers** tab shows only them. When you reply, the reviewer
sees your reply; **Resolve** marks it done for them too. Your team's own
comments never show to reviewers, and reviewers of one version don't see
comments on another.

![Reviewer comments in the Comments panel](images/review-team.png)

## Version history

**Option+H** opens Version History. A version is saved two minutes after
people stop editing, with who edited and when. **Save Version…** saves a
named version now. **Preview** opens an older version read-only, and
**Restore This Version** brings it back for everyone.

Named versions are kept for as long as the project exists. Automatic
versions from the last 30 days are all kept; before that, the last one of
each day stays.

## Project Audio and folders

The **Project Audio** section of the browser lists every file in the project,
for everyone. Make folders with **New Folder…** and drag files into them.
**Show Unused Only** finds files no clip uses. **Delete from Project**
removes one for everyone (Undo brings it back).

## My Library and Places

- **My Library** holds audio from all your projects. Adding a file from there
  needs no upload.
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
