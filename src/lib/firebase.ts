import { initializeApp, getApps, getApp } from "firebase/app";
import { getAnalytics, isSupported } from "firebase/analytics";
import { getAuth } from "firebase/auth";
import { getFirestore } from "firebase/firestore";
import { getFunctions } from "firebase/functions";

/**
 * Firebase configuration for SwiftClick (`getswiftclick`).
 *
 * IMPORTANT: Only import this module from the `main` control window
 * (e.g. AccountTab, LicenseTab, MainWindow). Never import it from `pill`
 * or top-level App entrypoints so the floating overlay stays lightweight.
 */
const firebaseConfig = {
  apiKey: "AIzaSyCxUBHBrw8exFinurUzNmHMo7B4aXb5H9A",
  authDomain: "getswiftclick.firebaseapp.com",
  projectId: "getswiftclick",
  storageBucket: "getswiftclick.firebasestorage.app",
  messagingSenderId: "398234735172",
  appId: "1:398234735172:web:768fcc5a73928e2904e211",
  measurementId: "G-R98ZFKQXQB",
};

export const firebaseApp = getApps().length ? getApp() : initializeApp(firebaseConfig);
export const auth = getAuth(firebaseApp);
export const db = getFirestore(firebaseApp);
export const functions = getFunctions(firebaseApp);

let analyticsInitialized = false;

/**
 * Safely initialize Firebase Analytics in environments that support it
 * (skips gracefully inside restricted desktop WebViews).
 */
export function initAnalytics(): void {
  if (analyticsInitialized) return;
  analyticsInitialized = true;

  isSupported()
    .then((supported) => {
      if (supported) {
        getAnalytics(firebaseApp);
      }
    })
    .catch(() => {
      // Analytics is optional in desktop WebViews.
    });
}
