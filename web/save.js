// One record per changed cell, with separate keys for each seed and Ember Isles.
export async function openSave(seed) {
  const world = seed ?? "isles";
  const store = "edits";
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open("voxel42-blocks-v2", 1);
    req.onupgradeneeded = () => req.result.createObjectStore(store);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
  const edits = await new Promise((resolve, reject) => {
    const range = IDBKeyRange.bound([world], [world, []]);
    const req = db.transaction(store).objectStore(store).getAll(range);
    req.onsuccess = () => resolve(BigInt64Array.from(req.result.flat(), BigInt));
    req.onerror = () => reject(req.error);
  });
  return {
    edits,
    put([x, y, z, value]) {
      return new Promise((resolve, reject) => {
        const tx = db.transaction(store, "readwrite");
        // IndexedDB keys cannot be BigInt. Decimal strings preserve all 64 bits.
        const point = [x, y, z].map(String);
        tx.objectStore(store).put([...point, value], [world, ...point]);
        tx.oncomplete = resolve;
        tx.onabort = () => reject(tx.error);
      });
    }
  };
}
