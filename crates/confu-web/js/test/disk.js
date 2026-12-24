// A stand-in for the browser's database, for tests.

/** As much of a database as the store asks for; what it holds outlives the
 * page. `full` makes every write fail. */
export class Disk {
  constructor() {
    this.stores = new Map();
    this.full = false;
  }

  open() {
    const asked = {};
    const later = (request, result) => {
      queueMicrotask(() => {
        request.result = result;
        request.onsuccess?.();
      });
      return request;
    };
    const db = {
      createObjectStore: (name) => this.stores.set(name, new Map()),
      close() {},
      transaction: () => {
        const puts = [];
        const tx = {
          objectStore: (name) => ({
            get: (key) => later({}, this.stores.get(name).get(key)),
            count: (key) => later({}, Number(this.stores.get(name).has(key))),
            put: (value, key) => puts.push([name, key, structuredClone(value)]),
          }),
          commit: () => queueMicrotask(() => {
            if (this.full) {
              tx.error = new DOMException('test', 'QuotaExceededError');
              return tx.onabort();
            }
            for (const [name, key, value] of puts) this.stores.get(name).set(key, value);
            tx.oncomplete();
          }),
        };
        return tx;
      },
    };
    queueMicrotask(() => {
      asked.result = db;
      if (!this.stores.size) asked.onupgradeneeded();
      asked.onsuccess();
    });
    return asked;
  }
}
