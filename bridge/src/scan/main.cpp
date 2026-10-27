// togeda-scan (macOS): the plug-in scan helper (Scan.h) as a plain tool in
// Contents/Helpers. Run as the app's own executable, every helper was a new
// "Togeda Bridge" in the Dock, one after another during a scan (Leo,
// 2026-10-27). A tool outside Contents/MacOS isn't an app, so it gets none,
// even when a plug-in starts AppKit while it is read.
#include "Scan.h"

int main(int argc, char** argv) {
    int rc = 1;
    bridge::runScanHelper(argc, argv, rc);
    return rc;
}
