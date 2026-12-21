// One record per changed cell, with separate keys for each seed and Ember Isles.
export async function openSave(seed) {
  const world = seed ?? "isles";
  const store = "edits";
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open("voxel42-blocks-v4", 1);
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
  // A placement can join two trunks. Commit their offsets together, so a
  // reload can never see a partially updated grain pattern.
  function putBatch(records) {
    return new Promise((resolve, reject) => {
      const tx = db.transaction(store, "readwrite");
      const changes = tx.objectStore(store);
      for (let i = 0; i < records.length; i += 4) {
        // IndexedDB keys cannot be BigInt. Decimal strings preserve all 64 bits.
        const point = [records[i], records[i+1], records[i+2]].map(String);
        changes.put([...point, records[i+3]], [world, ...point]);
      }
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    });
  }
  return { edits, put: putBatch, putBatch };
}
