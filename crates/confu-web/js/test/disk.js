// A stand-in for the browser's database, for tests.

/** As much of a database as the store asks for; what it holds outlives the
 * page. `full` makes every write fail, and so does one past `room` entries. */
export class Disk {
  constructor() {
    this.stores = new Map();
    this.full = false;
    this.room = Infinity;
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
            getAll: () => later({}, [...this.stores.get(name).values()]),
            getAllKeys: () => later({}, [...this.stores.get(name).keys()]),
            put: (value, key) => puts.push([name, key, structuredClone(value)]),
            delete: (key) => puts.push([name, key]),
          }),
          commit: () => queueMicrotask(() => {
            const more = puts.filter(([name, , value]) => name === 'pcm' && value).length;
            if (this.full || (more && this.stores.get('pcm').size + more > this.room)) {
              tx.error = new DOMException('test', 'QuotaExceededError');
              return tx.onabort();
            }
            for (const [name, key, value] of puts) {
              if (value) this.stores.get(name).set(key, value);
              else this.stores.get(name).delete(key);
            }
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
