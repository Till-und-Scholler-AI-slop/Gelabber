// A small IndexedDB database of this device (GEL-339, GEL-348): object
// stores, and work on them in one transaction. Without IndexedDB, or with a
// full or broken one, work comes to `null` and nobody is told.

type StoreOptions = Record<string, IDBObjectStoreParameters | undefined>;

export type Stores<Options extends StoreOptions> = {
  [Name in keyof Options]: IDBObjectStore;
};

/**
 * The database `name` with these stores. Raise `version` when what is stored
 * changes shape: another version's data is deleted, never converted. The
 * answer runs `work` in one transaction: all of it is stored, or nothing.
 */
export function deviceDatabase<Options extends StoreOptions>(
  name: string,
  version: number,
  options: Options,
): <T>(work: (stores: Stores<Options>) => T | Promise<T>) => Promise<T | null> {
  const names = Object.keys(options);
  let connection: Promise<IDBDatabase> | null = null;

  function database(): Promise<IDBDatabase> {
    connection ??= connect().catch((error: unknown) => {
      connection = null;
      throw error;
    });
    return connection;
  }

  async function connect(): Promise<IDBDatabase> {
    const db = await open().catch(async (error: unknown) => {
      // A newer version of the app was here.
      if (!(error instanceof DOMException && error.name === "VersionError"))
        throw error;
      await answer(indexedDB.deleteDatabase(name));
      return open();
    });
    const gone = () => {
      connection = null;
    };
    db.onversionchange = () => {
      db.close();
      gone();
    };
    db.onclose = gone;
    return db;
  }

  function open(): Promise<IDBDatabase> {
    const request = indexedDB.open(name, version);
    request.onupgradeneeded = () => {
      const db = request.result;
      for (const store of [...db.objectStoreNames]) db.deleteObjectStore(store);
      for (const store of names) db.createObjectStore(store, options[store]);
    };
    return answer(request);
  }

  return async (work) => {
    try {
      const transaction = (await database()).transaction(names, "readwrite");
      const stored = new Promise<void>((resolve, reject) => {
        transaction.oncomplete = () => resolve();
        transaction.onabort = () => reject(transaction.error);
      });
      const stores = Object.fromEntries(
        names.map((store) => [store, transaction.objectStore(store)]),
      ) as Stores<Options>;
      const [result] = await Promise.all([work(stores), stored]);
      return result;
    } catch {
      return null;
    }
  };
}

export function answer<T>(request: IDBRequest<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}
