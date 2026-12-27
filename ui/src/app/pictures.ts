// Pictures from the person's disk, made ready to live in a template.

export interface Picture {
  name: string;
  /** PNG or JPEG in base64. */
  data: string;
  w: number;
  h: number;
}

/** A template holds 4 MB in all, and base64 takes a third more than the file. */
const MOST_BYTES = 750_000;
const MOST_PIXELS = 2400;

/** Ask for a file. Never answers when the person changes their mind. */
export function chooseFile(): Promise<File> {
  return new Promise((done) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/*';
    input.addEventListener('change', () => input.files?.[0] && done(input.files[0]));
    input.click();
  });
}

/**
 * A picture the engine can print, or `null` when the browser cannot read it.
 * A PNG or JPEG of a reasonable size goes in as it is. The rest is drawn
 * again: other formats, photos too large for a page, and those a phone took
 * sideways, whose rotation only a browser would notice.
 */
export async function readPicture(file: File): Promise<Picture | null> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const png = bytes[0] === 0x89 && bytes[1] === 0x50;
  const jpeg = bytes[0] === 0xff && bytes[1] === 0xd8;
  const data = base64(bytes);
  try {
    const image = new Image();
    // Not a `blob:` address: the page only lets in pictures it carries itself.
    image.src = `data:${file.type};base64,${data}`;
    await image.decode();
    // A drawing with no size of its own still has proportions to keep.
    const [w, h] = [image.naturalWidth || 300, image.naturalHeight || 300];
    const small = bytes.length <= MOST_BYTES && Math.max(w, h) <= MOST_PIXELS;
    if (small && (png || (jpeg && !turned(bytes)))) return { name: file.name, data, w, h };

    const vector = file.type === 'image/svg+xml';
    let scale = (vector ? 1200 : Math.min(MOST_PIXELS, Math.max(w, h))) / Math.max(w, h);
    for (;;) {
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(w * scale));
      canvas.height = Math.max(1, Math.round(h * scale));
      canvas.getContext('2d')!.drawImage(image, 0, 0, canvas.width, canvas.height);
      const blob = await new Promise<Blob | null>((done) => canvas.toBlob(done, jpeg ? 'image/jpeg' : 'image/png', 0.88));
      if (!blob) return null;
      if (blob.size <= MOST_BYTES) {
        return { name: file.name, data: base64(new Uint8Array(await blob.arrayBuffer())), w: canvas.width, h: canvas.height };
      }
      scale *= 0.75;
    }
  } catch {
    return null;
  }
}

/** Whether a JPEG says it has to be rotated or mirrored to be seen right. */
export function turned(b: Uint8Array): boolean {
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let at = 2;
  while (at + 4 <= b.length && b[at] === 0xff) {
    const [mark, size] = [b[at + 1], v.getUint16(at + 2)];
    // The pixels start: what describes them is over.
    if (mark === 0xda) return false;
    const exif = at + 10;
    if (mark === 0xe1 && size >= 16 && exif + 8 <= b.length && v.getUint32(at + 4) === 0x45786966) {
      const little = v.getUint16(exif) === 0x4949;
      const list = exif + v.getUint32(exif + 4, little);
      const count = list + 2 <= b.length ? v.getUint16(list, little) : 0;
      for (let i = 0; i < count; i++) {
        const entry = list + 2 + i * 12;
        if (entry + 12 > b.length) return false;
        if (v.getUint16(entry, little) === 0x0112) return v.getUint16(entry + 8, little) > 1;
      }
    }
    at += 2 + size;
  }
  return false;
}

function base64(b: Uint8Array): string {
  let s = '';
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return btoa(s);
}
