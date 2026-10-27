// "Togeda Bridge Helper.app" (macOS): the plug-in scan helper (Scan.h), in the
// app's Contents/Helpers. Run as the app's own executable, every helper was
// another "Togeda Bridge" in the Dock during a scan, and a plain tool inside
// the bundle still showed as "Running in Background" (Leo, 2026-10-27). As
// its own app marked LSBackgroundOnly (HelperInfo.plist.in), it gets none,
// even when a plug-in starts AppKit while it is read.
#include "Scan.h"

int main(int argc, char** argv) {
    int rc = 1;
    bridge::runScanHelper(argc, argv, rc);
    return rc;
}
