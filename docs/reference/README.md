# DAW manuals map

Searchable map of four DAW manuals plus Ardour's source code, so a thread (or Leo) can find how Pro Tools,
Logic, Ableton Live or Bitwig handle any feature without rereading the manuals.
Built 2026-10-29 from the current English manuals.

| Manual | Version | Source | Size |
|---|---|---|---|
| Pro Tools Reference Guide | 2026.4 | [PDF](https://resources.avid.com/SupportFiles/PT/Pro_Tools_Reference_Guide_2026.4.pdf) | 2,221 pages, 75 chapters, 3,100 sections |
| Pro Tools Shortcuts Guide | 2026.4 | [PDF](https://resources.avid.com/SupportFiles/PT/Pro_Tools_Shortcuts_2026.4.pdf) | 92 pages, 12 chapters |
| Logic Pro User Guide (Mac) | 12.3 | [web](https://support.apple.com/guide/logicpro/) | 28 chapters, 1,975 help topics |
| Ableton Live 12 Reference Manual | 12 | [web](https://www.ableton.com/en/live-manual/12/) | 43 chapters, 1,060 sections |
| Ardour source (GPL, read only) | main cc2b139 | [GitHub](https://github.com/Ardour/ardour) | feature map + 1,650 files with their classes, in `ardour/` |
| Bitwig Studio User Guide | 5.3 | [PDF](https://www.bitwig.com/media/bitwig_userguide/pdf/Bitwig_Studio_User_Guide_English_XfuP7Nz.pdf) | 696 pages, 20 chapters, 800 sections |

## How to look something up

1. **Common features**: `TOPICS.md` maps ~36 features (fades, playlists,
   Beat Detective, tempo map, VCAs, Strip Silence, AAF...) to the matching
   section in each manual, with Togeda's status.
2. **Anything else**: grep the indexes. One line per section: page or link,
   title, first sentence.
   `grep -i 'strip silence' */INDEX*.md`
3. **The full text**: each index chapter heading names its text file
   (for example `guide/33-fades-and-crossfades.md`). Open it and search for the
   section title; sections are `##`/`###` headings with their page or URL.
   PDF text carries `<!-- p.N -->` page markers.
4. **Ardour**: `ardour/README.md` maps features to source files;
   `ardour/FILES.md` lists every file with the classes it declares. GPL:
   read for behavior, never copy code.
5. **Cite** with the page link (`<pdf>#page=N`, the viewer page, not the
   printed number) or the web URL, so Leo can open it on his phone.

## Where things are

- Project files `/mnt/project-files/browser-daw/reference/`: everything,
  including the full text (`<daw>/guide|manual|shortcuts/*.md`) and `tools/`
  (the scripts that rebuild it).
- GitHub `LeonidStern/togeda` `docs/reference/`: this README, `TOPICS.md`
  and the indexes only. The manuals' full text is the vendors' copyrighted
  work, so it stays in project files and is rebuilt from the sources with
  `tools/` when needed.

## Rebuilding for a new version

Needs `pdftotext` (poppler), Python 3 with `pypdf`, `bs4`, `lxml`.
`tools/outline.py <pdf> <out.json>` reads a PDF's bookmarks;
`tools/split.py <pdf> <outline.json> <outdir> <layout 0|1> <name> <url>`
splits it by chapter and section (layout 1 for the shortcut tables);
`tools/ableton.py` and `tools/logic.py` crawl the web manuals;
`tools/ardour_files.py <checkout> <out.md> <commit>` lists Ardour's files;
`tools/index.py <root>` writes the INDEX files and `tools/topics.py <root>`
writes TOPICS.md (feature rows and Togeda status are at the top of it).
Avid's PDF names follow `Pro_Tools_Reference_Guide_<version>.pdf`.
