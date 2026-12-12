// Times the page's own work for the stats (G3): how long a frame took to
// run and paint. It measures and places nothing, so it alone on the page
// may read the wall clock (A1).

/** Starts timing; the returned function gives the milliseconds since. */
export const stopwatch = () => {
  const began = performance.now();
  return () => performance.now() - began;
};
