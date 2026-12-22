// Times the page's own work for the stats (G3), and holds an event's stamp
// to the page's clock. It places no sound, so it alone on the page may read
// the wall clock (A1).

/** Starts timing; the returned function gives the milliseconds since. */
export const stopwatch = () => {
  const began = performance.now();
  return () => performance.now() - began;
};

/** An event's time stamp, now at the latest: a browser under automation may
 * stamp a press by another clock, and a stamp ahead would hold back
 * everything timed after it. */
export const stamped = (event) => Math.min(event.timeStamp, performance.now());
