// One entry per changed coordinate, scoped to this version of the demo map.
// Repeated edits to a cell overwrite the previous value.
const STORE = "ember-isles-v1";

export async function openSave() {
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open("voxel42", 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  const edits = await new Promise((resolve, reject) => {
    const req = db.transaction(STORE).objectStore(STORE).getAll();
    req.onsuccess = () => resolve(Int32Array.from(req.result.flat()));
    req.onerror = () => reject(req.error);
  });
  return {
    edits,
    put(cell) {
      return new Promise((resolve, reject) => {
        const tx = db.transaction(STORE, "readwrite");
        tx.objectStore(STORE).put(Array.from(cell), Array.from(cell.slice(0, 3)));
        tx.oncomplete = resolve;
        tx.onabort = () => reject(tx.error);
      });
    }
  };
}
