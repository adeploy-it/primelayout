// Where an exported file goes: where the person says, in the system's own
// window, or among the downloads in a browser that has none to open.

interface Wanted {
  name: string;
  mime: string;
}

/** The part of `FileSystemFileHandle` used here; TypeScript's lacks `remove`. */
interface Handle {
  name: string;
  getFile(): Promise<Blob>;
  createWritable(): Promise<{ write(data: Blob): Promise<void>; close(): Promise<void> }>;
  remove?(): Promise<void>;
}

type Ask = (options: object) => Promise<Handle>;

export interface Place {
  /** Write the file; answers the name it got. */
  write(blob: Blob): Promise<string>;
  /** There is nothing to write after all. */
  leave(): Promise<void>;
}

/**
 * Ask where to save, `null` if the person gives up. The browser opens the
 * window only just after a click: ask before doing anything long.
 */
export async function place(
  { name, mime }: Wanted,
  ask = (globalThis as { showSaveFilePicker?: Ask }).showSaveFilePicker,
  otherwise = download,
): Promise<Place | null> {
  const downloads: Place = { write: async (blob) => (otherwise(blob, name), name), leave: async () => {} };
  if (!ask) return downloads;
  let handle: Handle;
  try {
    const accept = { [mime]: [name.slice(name.lastIndexOf('.'))] };
    handle = await ask.call(globalThis, { suggestedName: name, types: [{ accept }] });
  } catch (e) {
    return (e as Error).name === 'AbortError' ? null : downloads;
  }
  return {
    async write(blob) {
      const file = await handle.createWritable();
      await file.write(blob);
      await file.close();
      return handle.name;
    },
    async leave() {
      // The window makes the file as soon as it is named.
      if (!(await handle.getFile()).size) await handle.remove?.();
    },
  };
}

export function download(blob: Blob, name: string) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
}
