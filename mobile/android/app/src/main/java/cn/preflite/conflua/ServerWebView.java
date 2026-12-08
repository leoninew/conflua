package cn.preflite.conflua;

import android.content.Context;
import android.util.AttributeSet;
import com.getcapacitor.CapacitorWebView;

public final class ServerWebView extends CapacitorWebView {
    private String activeOrigin;

    public ServerWebView(Context context, AttributeSet attributes) {
        super(context, attributes);
    }

    void start(String origin) {
        start(origin, origin);
    }

    void start(String origin, String entryUrl) {
        activeOrigin = origin;
        String target = (entryUrl != null && GateUrlPolicy.classify(entryUrl, origin) == GateUrlPolicy.Navigation.GATE)
            ? entryUrl
            : origin;
        loadUrl(target);
    }

    @Override
    public void loadUrl(String url) {
        if (activeOrigin != null && GateUrlPolicy.classify(url, activeOrigin) == GateUrlPolicy.Navigation.GATE) {
            super.loadUrl(url);
        }
    }
}
