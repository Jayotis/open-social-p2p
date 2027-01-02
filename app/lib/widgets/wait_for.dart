import 'dart:async';

import 'package:flutter/material.dart';

/// What's being waited for now.
Route<void>? _now;

/// Waits for [what] with [words] over everything else. Null if that's over
/// before it came: she went back, or opened something else, and then
/// whatever comes of it isn't for her any more.
///
/// It takes away its own dialog and nothing else. The phone's own Back closes
/// a dialog that a tap beside it doesn't, so what's on top by then may be the
/// page under it.
Future<({T value})?> waitFor<T>(
  BuildContext context,
  String words,
  Future<T> Function() what,
) async {
  final navigator = Navigator.of(context, rootNavigator: true);
  void close(Route<void>? route) {
    if (route != null && route.isActive) navigator.removeRoute(route);
  }

  close(_now);
  final route = DialogRoute<void>(
    context: context,
    barrierDismissible: false,
    builder: (_) => AlertDialog(
      content: Row(
        children: [
          const CircularProgressIndicator(),
          const SizedBox(width: 16),
          Expanded(child: Text(words)),
        ],
      ),
    ),
  );
  _now = route;
  unawaited(navigator.push(route));
  try {
    final value = await what();
    return route.isActive ? (value: value) : null;
  } catch (_) {
    if (!route.isActive) return null;
    rethrow;
  } finally {
    close(route);
    if (identical(_now, route)) _now = null;
  }
}
