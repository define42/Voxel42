// Keep the original islands database readable, and version seeded worlds
// independently. Only the most recent change for each coordinate is needed.
export async function openSave(seed) {
  const legacy = seed === undefined;
  const name = legacy ? "voxel42" : "voxel42-terrain-v1";
  const store = legacy ? "ember-isles-v1" : "edits";
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open(name, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(store);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  const edits = await new Promise((resolve, reject) => {
    const range = legacy ? undefined : IDBKeyRange.bound([seed], [seed, []]);
    const req = db.transaction(store).objectStore(store).getAll(range);
    req.onsuccess = () => resolve(Int32Array.from(req.result.flat()));
    req.onerror = () => reject(req.error);
  });
  return {
    edits,
    put(cell) {
      return new Promise((resolve, reject) => {
        const tx = db.transaction(store, "readwrite");
        const point = Array.from(cell.slice(0, 3));
        tx.objectStore(store).put(Array.from(cell), legacy ? point : [seed, ...point]);
        tx.oncomplete = resolve;
        tx.onabort = () => reject(tx.error);
      });
    }
  };
}
