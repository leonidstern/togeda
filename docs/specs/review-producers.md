# Producer panel review: browser DAW MVP

2026-10-26. A simulated panel of three working producers, each answering independently, on the MVP as scoped in `README.md`: share by link, live co-editing, drag-in and exporter plug-in, arrangement tools, a mixer with volume, pan, mute, solo and meters only, comments, versions and export. These are informed guesses, not research. Use them to plan real interviews.

## A) Electronic/pop, Ableton Live, writes with topliners

1. **Stage.** Not the idea stage: ideas live in MIDI and sound design, so I won't leave Live for that. I'd open it when the topliner's vocals come back: picking takes, building a comp with the writer, moving the second chorus, and the pre-mix review with the artist or label. Not for the final mix, which needs automation and effects. I disagree with the owner's "near-final" guess. My use is the middle of the song, after the beat and before the mix.
2. **Must do:**
   - Send my whole Live set in one pass. If I need a plug-in on every track and a real-time play-through per track, I won't do it.
   - Re-send after I change a sound in Live, and have the new audio replace the old clips without losing the edits made in the browser.
   - Handle vocal takes properly: stacked takes per part, quick audition, choose a take for each section.
   - Let the writer or artist listen on a phone and leave timestamped comments without making an account.
3. **Deal-breakers:**
   - No in-browser recording. My topliners still record somewhere else and send files. That's no worse than today, but no better either.
   - A re-send that duplicates tracks or breaks alignment.
   - Exported tracks that come back as different lengths or with offset starts.
4. **Don't need:** live Figma cursors (we never edit at the same moment; we take turns), the loop tool, meters, and fancy section tools beyond "cut/copy/move these bars".
5. **Back to my DAW:** consolidated 24-bit WAVs, all starting at bar 1, all the same length, named "Vox Lead Comp" and so on, at the session rate. A marker list would be a bonus. I do 3-6 round trips per song, so each one must take minutes and I must never re-align anything by hand. A Live set file would be gold, but I know that's later.

## B) Band/rock/indie, Logic Pro and Pro Tools, hands off to a mix engineer

1. **Stage.** This is the persona it fits best. I'd use it to collect home-recorded parts from the band, to choose takes with the band, for pre-mix review and sign-off, and for the handoff to the mixer. I'd never leave Logic or Pro Tools for drum editing, timing and tuning fixes, detailed comping, or mixing. The owner's "final or near-final" guess is about right for me, but it starts earlier, at "parts are coming in".
2. **Must do:**
   - Line up dropped WAVs exactly, sample-accurate. Read the BWF timestamp or assume bar 1. Convert 44.1/48 kHz silently. Never drift.
   - Show multiple takes per part, labelled with who played it and which take, so the band can vote with comments instead of 40 WhatsApp messages.
   - Give every band member a link that plays on a phone, with timeline comments. That alone replaces my WhatsApp thread.
   - Keep versions with A/B compare ("v3 vs v4 rough"), so sign-off is explicit and recorded.
   - Produce a handoff package: stems plus a rough mix reference plus the comment notes, in one download for the mixer.
3. **Deal-breakers:**
   - Making band members install anything or learn a DAW. Half of them use GarageBand or a phone.
   - A misaligned take, even once, because trust is gone after that.
   - One tempo is fine only if audio stays put. Some of our songs have no click or have tempo changes. Don't make me declare a tempo just to align files.
4. **Don't need:** live cursors (bands are async), loop, and most section tools. The exporter plug-in matters less to me than rock-solid drag-in. A Pro Tools AAX version would be the only one my engineers care about.
5. **Back to my DAW:** mostly one way. I import consolidated WAVs from zero once, then send the mixer the same files. AAF or OMF for Pro Tools would beat loose WAVs, but loose WAVs are acceptable. I'd do 1-2 round trips, plus a final review of the mixer's bounce back in the browser for sign-off.

## C) Hip-hop/beats, FL Studio, Discord

1. **Stage.** Beats are made in FL: piano roll, samples, 808 glides. That's all MIDI and plug-ins, so I'd never do it here. I'd open it when vocals come back on my beat: hearing them in place, cutting 8 bars, moving the hook, deciding with the rapper or co-producer. Honestly, the owner is wrong for my genre. "Near-final" happens in a studio with an engineer. My gap is the messy middle.
2. **Must do:**
   - Make the link work inside Discord: inline preview, plays instantly, no sign-up to listen or comment.
   - Let the rapper record a quick scratch take on the beat. Without that, the rapper still records elsewhere, and this becomes Discord with extra steps.
   - Protect my beat: a listen-only link with no download, plus a log of who got which version. Leaked beats cost me money.
   - Make it fast. Dropping a 2-track and a vocal must be playable in seconds, not after an upload/transcode wait.
3. **Deal-breakers:**
   - No in-browser recording. I'd bounce after a day for that alone. My rappers don't own a DAW and record on phones or at a studio.
   - A forced account for the rapper.
   - Upload waits.
   - Any doubt about who owns or can download the beat.
4. **Don't need:** live cursors, the mixer beyond volume and mute, meters, loop, version history beyond "previous vs current", and the exporter plug-in. FL's "split mixer tracks" render plus drag-in is fine for me.
5. **Back to my DAW:** dry vocal WAVs from bar 1 at the beat's tempo, plus the new arrangement as a printed 2-track or a list of bar edits. I do 1-2 round trips, then it goes to the engineer.

## Panel synthesis

**Where they agree on the real job.** None of them wants another DAW. They want a shared **listen, decide and hand back room** between DAWs:

- collect parts from people who aren't producers;
- line the parts up;
- pick takes and fix the arrangement together;
- comment and sign off;
- send clean, aligned audio back.

The real competitor is Dropbox plus WhatsApp or Discord, not Ableton. Everyone works asynchronously, so nobody values live cursors. Disagreements:

- **Exporter plug-in:** A wants it, B and C are fine with drag-in.
- **In-browser recording:** C (and partly A) call it a deal-breaker; B doesn't need it.
- **When they'd use it:** for B, the owner's "final or near-final" guess holds. For A and C, the use is mid-song, when parts come back.

**Recommended MVP focus**

1. A zero-friction link. Anyone can listen and comment on a phone with no account, and the link previews in Discord and WhatsApp. Edit rights require sign-in.
2. Drag-in you can trust. Files align sample-accurately to bar 1 or their BWF timestamp, sample rates convert automatically, tracks are named from the files, and files can be added to an existing project.
3. Takes as a first-class object: several takes per part, labelled by person, quick to audition, with one chosen per section.
4. Timeline comments, plus versions with A/B compare and an explicit "approved" mark for sign-off.
5. Arrangement tools for "cut, copy and move these bars" across all tracks, plus trim, split and fades. That is enough for song-structure decisions.
6. Export back: consolidated, same-length, named stems from zero at the project rate, a mixdown for review, and a markers and comments sheet for the mixer.
7. A rough mix with volume, pan, mute and solo, which is already in scope. Keep it, but don't polish it.
8. Access control on links: listen-only, no-download and comment-only.

**Cut or postpone**

- Live co-editing cursors. Keep a lightweight "who's here" instead, and save the sync and presence engineering.
- The loop tool, and meters beyond a simple clip indicator.
- The exporter plug-in across all hosts. If it stays, ship one format (VST3/AU) as a beta, and only if it sends the whole session in one pass and re-sends replace clips in place.
- Fancy section tools beyond bar-range cut, copy and move.

**Add soon after the MVP** (it's out of scope, but it was the top request from two of the three): a quick scratch vocal recording in the browser.

**Riskiest assumption to test first.** The owner's plan assumes producers will treat edits made in the browser as real and carry them back into their own DAW, instead of only listening and commenting there and then redoing everything locally. If they only listen and comment, the product is a review tool (like Pibox or Filepass), and the editing and co-editing scope is wasted.

How to test it: run 6-9 real songs (2-3 per genre) through a clickable prototype or a concierge version. Count how often browser edits come back via the stem export, and how often producers redo the edits by hand. In the same test, check whether non-producers (a rapper, a band member, a topliner) open the link and act on it without being chased.
