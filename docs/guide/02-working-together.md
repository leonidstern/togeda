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
| **Can view** | Play the song, solo tracks, export, and map the **In every project** list to a MIDI controller |
| **Can comment** | All of the above, plus comment, reply and resolve |
| **Can edit** | Edit the song, invite people, and add an exported mix to Project Audio |
| **Owner** | All of the above, plus change roles, remove people, set link sharing and **Reset Link** |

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
