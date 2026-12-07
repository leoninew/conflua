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
        activeOrigin = origin;
        loadUrl(origin);
    }

    @Override
    public void loadUrl(String url) {
        if (activeOrigin != null && GateUrlPolicy.classify(url, activeOrigin) == GateUrlPolicy.Navigation.GATE) {
            super.loadUrl(url);
        }
    }
}
