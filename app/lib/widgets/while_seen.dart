import 'dart:async';

import 'package:flutter/material.dart';

/// Calls [read] every [every] while [child] can be seen: not under another
/// screen or dialog, not in a tab that isn't the open one, and not with the
/// app in the background, where the phone lets go of the node to save the
/// battery. When it's seen again it calls it at once. One call at a time.
class WhileSeen extends StatefulWidget {
  const WhileSeen({
    super.key,
    required this.read,
    required this.child,
    this.every = const Duration(seconds: 15),
  });

  final Future<void> Function() read;
  final Widget child;
  final Duration every;

  @override
  State<WhileSeen> createState() => _WhileSeenState();
}

class _WhileSeenState extends State<WhileSeen> with WidgetsBindingObserver {
  Timer? _timer;
  bool _shown = true;
  bool _inBackground = false;
  bool _reading = false;
  bool _first = true;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final shown =
        (ModalRoute.isCurrentOf(context) ?? true) &&
        TickerMode.valuesOf(context).enabled;
    final back = shown && !_shown;
    _shown = shown;
    // The screen itself reads when it opens.
    _follow(back: back && !_first);
    _first = false;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused) {
      _inBackground = true;
      _follow();
    } else if (state == AppLifecycleState.resumed && _inBackground) {
      _inBackground = false;
      _follow(back: true);
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _timer?.cancel();
    super.dispose();
  }

  void _follow({bool back = false}) {
    if (!_shown || _inBackground) {
      _timer?.cancel();
      _timer = null;
      return;
    }
    _timer ??= Timer.periodic(widget.every, (_) => _read());
    if (back) scheduleMicrotask(_read);
  }

  Future<void> _read() async {
    if (_reading || !mounted) return;
    _reading = true;
    try {
      await widget.read();
    } finally {
      _reading = false;
    }
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
