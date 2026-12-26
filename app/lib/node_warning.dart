/// The warning that her own node can't be reached, on Android, while the app
/// isn't on screen (ADR 0006, amended 2026-12-26). A node is always on, so
/// one that doesn't answer is in a fault its owner has to hear of.
///
/// It goes with the check for Activity, every 15 minutes or so, and with
/// nothing else of it: it has its own notification, its own channel in
/// Android's settings and its own file, and no setting of the app's turns it
/// off. A community that isn't arriving is another matter, told in Activity.
library;

import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';

import 'format.dart';
import 'src/rust/api/osp.dart';

const nodeWarningTitle = "Can't reach your node";

/// What the warning says under its title, given when the first check without
/// an answer was.
String nodeWarningBody(DateTime since, DateTime now) {
  final day = DateUtils.isSameDay(since.toLocal(), now.toLocal())
      ? ''
      : '${formatDate(since)} at ';
  return "It hasn't answered since $day${formatClock(since)}, though this "
      "phone has internet. Check that it's switched on and connected.";
}

/// Shows the warning and takes it away.
abstract interface class NodeWarningNotice {
  /// Whether it's shown: not while she doesn't allow notifications.
  Future<bool> show(String title, String body);

  Future<void> clear();
}

/// Keeps count of the checks without an answer, in a file of the app's own
/// directory: each check in the background starts from nothing.
class NodeWarning {
  NodeWarning(String dir, {this.notice = const _AndroidNotice()})
    : _file = File('$dir/node-unanswered');

  final NodeWarningNotice notice;

  /// There from the first check without an answer until the node answers.
  final File _file;

  /// One check in the background. The second in a row without an answer
  /// warns her, once. Returns whether the node answers and knows this phone.
  ///
  /// Only a check made while the phone [hasInternet], before and after, says
  /// anything of the node; one that isn't neither counts nor starts the count
  /// anew. The same goes for one that [ask] fails, a fault of the app's own,
  /// and for one that ends with the app [onScreen], where Home says it.
  Future<bool> check({
    required Future<NodeAnswer> Function() ask,
    required Future<bool> Function() hasInternet,
    required bool Function() onScreen,
    DateTime Function() now = DateTime.now,
  }) async {
    final hadInternet = await hasInternet();
    switch (await ask()) {
      case NodeAnswer.answered:
        await answered();
        return true;
      case NodeAnswer.notPaired:
        // It can be reached: the app has its own words for this one.
        await answered();
        return false;
      case NodeAnswer.noAnswer:
        if (hadInternet && await hasInternet() && !onScreen()) {
          await _unanswered(now());
        }
        return false;
    }
  }

  /// The node answers, a check or the app itself: the warning goes, and the
  /// count starts anew. Also when the phone forgets its node.
  Future<void> answered() async {
    try {
      if (!_file.existsSync()) return;
      // In this order, so a warning that didn't go is tried again.
      await notice.clear();
      if (_file.existsSync()) _file.deleteSync();
    } catch (e) {
      debugPrint('clearing the warning of the node: $e');
    }
  }

  Future<void> _unanswered(DateTime now) async {
    final before = _read();
    if (before == null) return _write(now, told: false);
    if (before.told) return;
    if (await notice.show(
      nodeWarningTitle,
      nodeWarningBody(before.since, now),
    )) {
      _write(before.since, told: true);
    }
  }

  /// When the first check without an answer was, and whether she was told.
  /// Null when the last check was answered, or the file can't be read.
  ({DateTime since, bool told})? _read() {
    try {
      final kept = jsonDecode(_file.readAsStringSync());
      return (
        since: DateTime.fromMillisecondsSinceEpoch(kept['since'] as int),
        told: kept['told'] as bool,
      );
    } catch (_) {
      return null;
    }
  }

  void _write(DateTime since, {required bool told}) {
    final kept = {'since': since.millisecondsSinceEpoch, 'told': told};
    _file.writeAsStringSync(jsonEncode(kept), flush: true);
  }
}

/// Whether the phone's internet works, by what Android found out by itself:
/// nothing is sent. Not while it can't be told.
Future<bool> phoneHasInternet() async {
  try {
    const network = MethodChannel('osp/phone_network'); // not shown
    return await network.invokeMethod<bool>('hasInternet') ?? false;
  } catch (e) {
    debugPrint("asking for the phone's internet: $e");
    return false;
  }
}

/// What a tap on the warning brings along.
const nodeWarningPayload = 'node'; // not shown

/// Activity's notification is 1.
const _notificationId = 2;

class _AndroidNotice implements NodeWarningNotice {
  const _AndroidNotice();

  static final _plugin = FlutterLocalNotificationsPlugin();

  @override
  Future<bool> show(String title, String body) async {
    final allowed = await _plugin
        .resolvePlatformSpecificImplementation<
          AndroidFlutterLocalNotificationsPlugin
        >()
        ?.areNotificationsEnabled();
    if (allowed != true) return false;
    await _plugin.show(
      id: _notificationId,
      title: title,
      body: body,
      notificationDetails: NotificationDetails(
        android: AndroidNotificationDetails(
          'node', // not shown
          'Your node',
          channelDescription: "When your phone can't reach your node",
          category: AndroidNotificationCategory.error,
          importance: Importance.high,
          priority: Priority.high,
          onlyAlertOnce: true,
          // It stays until the node answers, or she puts it away.
          autoCancel: false,
          styleInformation: BigTextStyleInformation(body),
        ),
      ),
      payload: nodeWarningPayload,
    );
    return true;
  }

  @override
  Future<void> clear() => _plugin.cancel(id: _notificationId);
}
