// One record per changed cell, with separate keys for each seed and Ember Isles.
export async function openSave(seed) {
  const world = seed ?? "isles";
  const store = "edits";
  // Only seeded worlds changed terrain. Ember Isles keeps its existing saves.
  const database = world === "isles" ? "voxel42-blocks-v8" : "voxel42-blocks-v10";
  const db = await new Promise((resolve, reject) => {
    const req = indexedDB.open(database, 1);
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
  // The "respawn" prefix is outside every block key range (numeric seed
  // or "isles").
  const respawns = await new Promise((resolve, reject) => {
    const tx = db.transaction(store, "readwrite");
    const range = IDBKeyRange.bound(["respawn", world], ["respawn", world, []]);
    const req = tx.objectStore(store).openCursor(range);
    const now = BigInt(Date.now()), records = [];
    req.onsuccess = () => {
      const cursor = req.result;
      if (!cursor) return;
      // Old deadlines have no death pose. Use an invalid variant for those.
      const saved = Array.isArray(cursor.value) ? cursor.value
        : [cursor.value, 0n, 0n, 0n, 0n, 0n, 0n, 0n, -1n];
      if (saved[0] <= now) cursor.delete();
      else if (saved.length === 9) records.push(...cursor.key.slice(2).map(BigInt), ...saved);
      cursor.continue();
    };
    tx.oncomplete = () => resolve(BigInt64Array.from(records));
    tx.onabort = () => reject(tx.error);
  });
  function putRespawn([x, z, kind, ...saved]) {
    return new Promise((resolve, reject) => {
      const tx = db.transaction(store, "readwrite");
      tx.objectStore(store).put(saved, ["respawn", world, String(x), String(z), String(kind)]);
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
    });
  }
  // Keep the source and all derived changes (water flow, joined trunks)
  // in one transaction so a reload can never see half an edit.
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
  return { edits, putBatch, respawns, putRespawn };
}
