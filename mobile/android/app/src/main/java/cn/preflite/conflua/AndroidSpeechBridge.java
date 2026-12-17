package cn.preflite.conflua;

import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.os.Bundle;
import android.speech.RecognizerIntent;
import android.speech.tts.TextToSpeech;
import android.speech.tts.UtteranceProgressListener;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

final class AndroidSpeechBridge {

    static final String STATE_START = "start";
    static final String STATE_DONE = "done";
    static final String STATE_ERROR = "error";
    static final String STATE_STOPPED = "stopped";

    interface StateListener {
        void onState(String utteranceId, String state);
    }

    private static final class PendingUtterance {
        final String utteranceId;
        final String text;
        final String lang;

        PendingUtterance(String utteranceId, String text, String lang) {
            this.utteranceId = utteranceId;
            this.text = text;
            this.lang = lang;
        }
    }

    private final Context appContext;
    private final StateListener listener;
    private TextToSpeech engine;
    private boolean initialized;
    private boolean initializing;
    private boolean destroyed;
    private String activeUtteranceId;
    private PendingUtterance pendingUtterance;

    AndroidSpeechBridge(Context context, StateListener listener) {
        this.appContext = context.getApplicationContext();
        this.listener = listener;
    }

    synchronized boolean speak(String utteranceId, String text, String lang) {
        if (destroyed) {
            return false;
        }
        String normalizedId = normalizeUtteranceId(utteranceId);
        String normalizedText = text == null ? "" : text.trim();
        if (normalizedId == null || normalizedText.isEmpty()) {
            return false;
        }
        if (initialized && engine != null) {
            return dispatchSpeakLocked(normalizedId, normalizedText, lang);
        }
        pendingUtterance = new PendingUtterance(normalizedId, normalizedText, lang);
        if (!initializing) {
            initializing = true;
            try {
                engine = new TextToSpeech(appContext, this::handleInit);
            } catch (RuntimeException error) {
                initializing = false;
                pendingUtterance = null;
                notifyState(normalizedId, STATE_ERROR);
                return false;
            }
        }
        return true;
    }

    synchronized void stop() {
        String previousId = activeUtteranceId;
        if (previousId == null && pendingUtterance != null) {
            previousId = pendingUtterance.utteranceId;
        }
        activeUtteranceId = null;
        pendingUtterance = null;
        if (engine != null && initialized) {
            try {
                engine.stop();
            } catch (RuntimeException ignored) {
                // Ignore teardown/engine race when stopping playback.
            }
        }
        if (previousId != null) {
            notifyState(previousId, STATE_STOPPED);
        }
    }

    synchronized void shutdown() {
        destroyed = true;
        activeUtteranceId = null;
        pendingUtterance = null;
        initialized = false;
        initializing = false;
        if (engine != null) {
            try {
                engine.stop();
                engine.shutdown();
            } catch (RuntimeException ignored) {
                // Ignore shutdown exceptions on OEM engines.
            }
            engine = null;
        }
    }

    private synchronized void handleInit(int status) {
        initializing = false;
        if (destroyed || engine == null) {
            return;
        }
        if (status != TextToSpeech.SUCCESS) {
            PendingUtterance failed = pendingUtterance;
            pendingUtterance = null;
            initialized = false;
            if (failed != null) {
                notifyState(failed.utteranceId, STATE_ERROR);
            }
            return;
        }
        initialized = true;
        engine.setOnUtteranceProgressListener(new UtteranceProgressListener() {
            @Override
            public void onStart(String utteranceId) {
                notifyState(utteranceId, STATE_START);
            }

            @Override
            public void onDone(String utteranceId) {
                clearActiveIfMatching(utteranceId);
                notifyState(utteranceId, STATE_DONE);
            }

            @Override
            public void onError(String utteranceId) {
                clearActiveIfMatching(utteranceId);
                notifyState(utteranceId, STATE_ERROR);
            }

            @Override
            public void onError(String utteranceId, int errorCode) {
                clearActiveIfMatching(utteranceId);
                notifyState(utteranceId, STATE_ERROR);
            }
        });
        PendingUtterance queued = pendingUtterance;
        pendingUtterance = null;
        if (queued != null) {
            dispatchSpeakLocked(queued.utteranceId, queued.text, queued.lang);
        }
    }

    private boolean dispatchSpeakLocked(String utteranceId, String text, String lang) {
        if (engine == null) {
            notifyState(utteranceId, STATE_ERROR);
            return false;
        }
        Locale locale = resolveLocale(lang);
        try {
            int langResult = engine.setLanguage(locale);
            if (langResult == TextToSpeech.LANG_MISSING_DATA
                || langResult == TextToSpeech.LANG_NOT_SUPPORTED) {
                engine.setLanguage(Locale.getDefault());
            }
        } catch (RuntimeException ignored) {
            // Keep default engine language if OEM rejects locale lookup.
        }
        activeUtteranceId = utteranceId;
        Bundle params = new Bundle();
        params.putString(TextToSpeech.Engine.KEY_PARAM_UTTERANCE_ID, utteranceId);
        int result;
        try {
            result = engine.speak(text, TextToSpeech.QUEUE_FLUSH, params, utteranceId);
        } catch (RuntimeException error) {
            result = TextToSpeech.ERROR;
        }
        if (result != TextToSpeech.SUCCESS) {
            clearActiveIfMatching(utteranceId);
            notifyState(utteranceId, STATE_ERROR);
            return false;
        }
        return true;
    }

    private synchronized void clearActiveIfMatching(String utteranceId) {
        if (utteranceId != null && utteranceId.equals(activeUtteranceId)) {
            activeUtteranceId = null;
        }
    }

    private void notifyState(String utteranceId, String state) {
        if (listener != null && utteranceId != null && !utteranceId.isEmpty()) {
            listener.onState(utteranceId, state);
        }
    }

    static String normalizeUtteranceId(String raw) {
        if (raw == null) {
            return null;
        }
        String trimmed = raw.trim();
        return trimmed.isEmpty() ? null : trimmed;
    }

    static Locale resolveLocale(String rawLang) {
        if (rawLang == null || rawLang.trim().isEmpty()) {
            return Locale.SIMPLIFIED_CHINESE;
        }
        String lower = rawLang.trim().toLowerCase(Locale.ROOT);
        if (lower.startsWith("zh")) {
            return Locale.SIMPLIFIED_CHINESE;
        }
        if (lower.startsWith("en")) {
            return Locale.US;
        }
        Locale parsed = Locale.forLanguageTag(rawLang.trim());
        return parsed.getLanguage().isEmpty() ? Locale.getDefault() : parsed;
    }

    static String buildStateEventDetailJson(String utteranceId, String state) {
        return "{\"utteranceId\":" + SimpleJson.quote(utteranceId)
            + ",\"state\":" + SimpleJson.quote(state) + "}";
    }

    static boolean isSpeechInputSupported(Context context) {
        if (context == null) {
            return false;
        }
        PackageManager pm = context.getPackageManager();
        if (pm == null) {
            return false;
        }
        Intent intent = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);
        return intent.resolveActivity(pm) != null;
    }

    static Intent createSpeechInputIntent(String rawLang, String prompt) {
        Intent intent = new Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH);
        intent.putExtra(
            RecognizerIntent.EXTRA_LANGUAGE_MODEL,
            RecognizerIntent.LANGUAGE_MODEL_FREE_FORM
        );
        Locale locale = resolveLocale(rawLang);
        intent.putExtra(RecognizerIntent.EXTRA_LANGUAGE, locale.toLanguageTag());
        intent.putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, false);
        intent.putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 1);
        if (prompt != null && !prompt.trim().isEmpty()) {
            intent.putExtra(RecognizerIntent.EXTRA_PROMPT, prompt.trim());
        }
        return intent;
    }

    static String extractFirstSpeechResult(Intent data) {
        if (data == null) {
            return null;
        }
        return extractFirstNonEmpty(data.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS));
    }

    static String extractFirstNonEmpty(List<String> matches) {
        if (matches == null || matches.isEmpty()) {
            return null;
        }
        for (String candidate : matches) {
            if (candidate != null) {
                String trimmed = candidate.trim();
                if (!trimmed.isEmpty()) {
                    return trimmed;
                }
            }
        }
        return null;
    }

    static String buildVoiceInputEventDetailJson(
        String requestId,
        String status,
        String text,
        String error
    ) {
        return "{\"requestId\":" + SimpleJson.quote(requestId != null ? requestId : "")
            + ",\"status\":" + SimpleJson.quote(status != null ? status : "")
            + ",\"text\":" + SimpleJson.quote(text != null ? text : "")
            + ",\"error\":" + SimpleJson.quote(error != null ? error : "")
            + "}";
    }
}
