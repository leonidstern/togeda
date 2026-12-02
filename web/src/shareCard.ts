// A review's square cover. (The link preview cards were drawn by the web editor, deleted 2026-12-02; the api still
// serves cards made before.)

/** A picked cover as the review keeps it: the middle square, at most 1,000 px, as a JPEG. */
export async function squareCover(file: Blob): Promise<Blob> {
  const bmp = await createImageBitmap(file);
  const side = Math.min(bmp.width, bmp.height), out = Math.min(1000, side);
  const el = document.createElement("canvas");
  el.width = el.height = out;
  el.getContext("2d")!.drawImage(bmp, (bmp.width - side) / 2, (bmp.height - side) / 2, side, side, 0, 0, out, out);
  bmp.close();
  return new Promise((ok, err) => el.toBlob((b) => (b ? ok(b) : err(new Error("couldn't read the picture"))), "image/jpeg", 0.86));
}

