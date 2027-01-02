import 'dart:convert';
import 'dart:io';

import 'package:clock/clock.dart';

/// Words she sent whose answer never came, to whom, and the salt they went
/// with: sent again with it, they're the same reply (`communityReply`).
typedef Tried = ({String text, String? to, String salt});

/// What she was writing in a thread, and the reply she was answering.
class ReplyDraft {
  const ReplyDraft({required this.text, this.to, this.name, this.tried});

  final String text;

  /// The reply it answers, and who wrote that one. Null for the post, or
  /// for what the page is about.
  final String? to;
  final String? name;
  final Tried? tried;
}

/// What the phone keeps for her writing in communities (Doc 46, R3, R6 and
/// R9): what she hadn't sent yet, where she has been told how others see her,
/// and of which ones she has read what a link to them shows.
/// In a file of the app's own, and nowhere else: nothing of it goes to her
/// node.
///
/// Written whole on every change, as `WaitingDeletes` is: the phone may stop
/// the app right after.
class CommunityNotes {
  CommunityNotes(this.file);

  final File file;

  /// Drafts kept. The one she left longest ago goes first.
  static const most = 50;

  Map<String, dynamic>? _held;

  Map<String, dynamic> get _all => _held ??= _read();

  Map<String, dynamic> _read() {
    try {
      return jsonDecode(file.readAsStringSync()) as Map<String, dynamic>;
    } catch (_) {
      // None yet, or a file that can't be read.
      return {};
    }
  }

  Map<String, dynamic> get _drafts =>
      _all.putIfAbsent('drafts', () => <String, dynamic>{})
          as Map<String, dynamic>;

  List<dynamic> get _told =>
      _all.putIfAbsent('told', () => <dynamic>[]) as List<dynamic>;

  List<dynamic> get _linked =>
      _all.putIfAbsent('linked', () => <dynamic>[]) as List<dynamic>;

  static String _key(String community, String post, String? under) =>
      '$community/$post/${under ?? ''}';

  ReplyDraft? draft(String community, String post, String? under) {
    final kept = _drafts[_key(community, post, under)];
    if (kept is! Map || kept['text'] is! String) return null;
    final tried = kept['tried'];
    return ReplyDraft(
      text: kept['text'] as String,
      to: kept['to'] as String?,
      name: kept['name'] as String?,
      tried: tried is! Map
          ? null
          : (
              text: tried['text'] as String,
              to: tried['to'] as String?,
              salt: tried['salt'] as String,
            ),
    );
  }

  /// [text] went, after she had left the page. What she has written since
  /// stays.
  void sent(String community, String post, String? under, String text) {
    if (draft(community, post, under)?.text.trim() != text) return;
    keep(community, post, under, const ReplyDraft(text: ''));
  }

  /// Keeps what she's writing. Without text it's gone.
  void keep(String community, String post, String? under, ReplyDraft draft) {
    final key = _key(community, post, under);
    if (draft.text.trim().isEmpty) {
      if (_drafts.remove(key) != null) _write();
      return;
    }
    _drafts.remove(key);
    _drafts[key] = {
      'text': draft.text,
      if (draft.to != null) 'to': draft.to,
      if (draft.name != null) 'name': draft.name,
      if (draft.tried case final tried?)
        'tried': {'text': tried.text, 'to': ?tried.to, 'salt': tried.salt},
      'at': clock.now().millisecondsSinceEpoch,
    };
    while (_drafts.length > most) {
      _drafts.remove(_drafts.keys.first);
    }
    _write();
  }

  /// Whether she has read there how others see her.
  bool wasTold(String community) => _told.contains(community);

  void told(String community) {
    if (wasTold(community)) return;
    _told.add(community);
    _write();
  }

  /// Whether she has read what a link to it shows.
  bool knowsLinks(String community) => _linked.contains(community);

  void linked(String community) {
    if (knowsLinks(community)) return;
    _linked.add(community);
    _write();
  }

  /// The phone is another node's now, or nobody's.
  void forget() {
    _held = {};
    try {
      if (file.existsSync()) file.deleteSync();
    } on FileSystemException {
      _write();
    }
  }

  void _write() {
    try {
      // Whole or not at all, even if the app is stopped halfway.
      final tmp = File('${file.path}.tmp');
      tmp.writeAsStringSync(jsonEncode(_all), flush: true);
      tmp.renameSync(file.path);
    } catch (_) {
      // It stays on the screen; it just isn't kept.
    }
  }
}
