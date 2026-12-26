// The two demo sessions that want something. The pill, the lit bars, the face and the words all read this.
const NAMES = ['billing', 'web'];
const read = () => { try { return JSON.parse(sessionStorage.done ?? '[]'); } catch { return []; } };
const done = new Set();
const load = () => { done.clear(); for (const name of read()) if (NAMES.includes(name)) done.add(name); };
load();
const readers = [];

const tell = () => {
  try { sessionStorage.done = JSON.stringify([...done]); } catch { /* storage is blocked: the next page asks again */ }
  for (const call of readers) call();
};
export const asks = (name) => !done.has(name);
export const left = () => NAMES.filter(asks);
export const answer = (name) => { done.add(name); tell(); };
export const askAgain = () => { done.clear(); tell(); };
/** The browser brought this page back as it was. Meanwhile the visitor may have answered on another one. */
export const catchUp = () => { const was = String(left()); load(); if (String(left()) !== was) tell(); };
/** Calls back now and after every change. */
export const onSessions = (call) => { readers.push(call); call(); };
