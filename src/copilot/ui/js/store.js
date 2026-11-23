export function createStore(initial) {
  let state = initial;
  const subscribers = new Set();
  return {
    get: () => state,
    set(update) {
      const previous = state;
      state = {...state, ...update};
      subscribers.forEach(listener => listener(state, previous));
    },
    subscribe(listener) {
      subscribers.add(listener);
      return () => subscribers.delete(listener);
    },
  };
}
