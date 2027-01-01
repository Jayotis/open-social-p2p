package com.flutter_rust_bridge.osp_mobile;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import io.flutter.embedding.engine.plugins.FlutterPlugin;
import io.flutter.plugin.common.MethodChannel;

/**
 * Tells the app whether the phone's internet works, for the warning that the
 * node can't be reached (lib/node_warning.dart). A plugin, as the check in the
 * background runs in an engine of its own, which has only plugins and none of
 * MainActivity's channels.
 *
 * It asks Android what Android already knows. Nothing is sent to anyone.
 */
public class PhoneNetworkPlugin implements FlutterPlugin {
    private MethodChannel channel;

    @Override
    public void onAttachedToEngine(FlutterPluginBinding binding) {
        Context context = binding.getApplicationContext();
        channel = new MethodChannel(binding.getBinaryMessenger(), "osp/phone_network");
        channel.setMethodCallHandler(
            (call, result) -> {
                if (call.method.equals("hasInternet")) {
                    result.success(hasInternet(context));
                } else {
                    result.notImplemented();
                }
            });
    }

    @Override
    public void onDetachedFromEngine(FlutterPluginBinding binding) {
        channel.setMethodCallHandler(null);
    }

    /**
     * Whether a network the phone is on was found to reach the internet, and
     * Android lets this app use it now.
     */
    @SuppressWarnings("deprecation") // getAllNetworks: the rest needs a callback
    private static boolean hasInternet(Context context) {
        ConnectivityManager networks =
            (ConnectivityManager) context.getSystemService(Context.CONNECTIVITY_SERVICE);
        // None as well while Android keeps this app off the network, as Data
        // Saver and a sleeping phone do.
        if (networks.getActiveNetwork() == null) return false;
        for (Network network : networks.getAllNetworks()) {
            NetworkCapabilities can = networks.getNetworkCapabilities(network);
            if (can != null
                && can.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                // Wi-Fi with no internet behind it, or a sign-in page, isn't.
                && can.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
                // Android takes a VPN's word for it, with nothing under it too.
                && !can.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
                return true;
            }
        }
        return false;
    }
}
