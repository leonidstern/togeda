// Where printed plug-ins fall silent after the end (an export's Tail "Until
// Silent", Commit Track): the app measures it (native/services/NativeExport.cpp
// ringOut, tested in native-export-test).

/** Below this (-80 dBFS) a print has rung out. */
export const SILENT = 1e-4;
