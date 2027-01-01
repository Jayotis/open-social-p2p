/// A thread of a community she looks at without subscribing (Doc 46, R7), as
/// it goes on the screen.
library;

import 'src/rust/api/osp.dart';

/// One kind of reaction, and how many people gave it.
typedef LookedReaction = ({String emoji, int count});

/// One reply on the screen.
class LookedRow {
  const LookedRow(this.reply, this.depth);

  final LookedAtReply reply;

  /// How deep it is on the page: 0 answers what the page is about.
  final int depth;
}

/// The replies read so far, each under what it answers, the oldest first. An
/// emoji on its own that nobody answered is a reaction, as it is for the
/// community's own people.
class LookedThread {
  LookedThread(
    Iterable<LookedAtReply> replies, {
    required bool Function(String text) oneEmoji,
  }) {
    final order = [...replies]
      ..sort((a, b) {
        final byDate = a.publishedMs.compareTo(b.publishedMs);
        return byDate != 0 ? byDate : a.id.compareTo(b.id);
      });
    for (final r in order) {
      _all[r.id] = r;
      _under.putIfAbsent(r.parent, () => []).add(r.id);
    }
    for (final MapEntry(key: on, value: ids) in _under.entries) {
      final by = <String, Set<String>>{};
      ids.removeWhere((id) {
        final r = _all[id]!;
        final text = r.text;
        if (text == null || _under.containsKey(id) || !oneEmoji(text)) {
          return false;
        }
        by.putIfAbsent(text.trim(), () => {}).add(r.authorIdentity);
        return true;
      });
      _reactions[on] = [
        for (final e in by.entries) (emoji: e.key, count: e.value.length),
      ];
    }
  }

  final _all = <String, LookedAtReply>{};
  final _under = <String?, List<String>>{};
  final _reactions = <String?, List<LookedReaction>>{};

  LookedAtReply? find(String id) => _all[id];

  /// On the reply [id], or on the post.
  List<LookedReaction> reactions([String? id]) => _reactions[id] ?? const [];

  /// What [id] stands under, from the top down.
  List<LookedAtReply> above(String id) {
    final up = <LookedAtReply>[];
    for (var at = _all[_all[id]?.parent]; at != null; at = _all[at.parent]) {
      up.add(at);
    }
    return up.reversed.toList();
  }

  /// What's under the post, or under the reply [about], from the top down.
  /// One whose words aren't shown is there only for what's under it, as it is
  /// for the community's own people.
  List<LookedRow> rows([String? about]) {
    final out = <LookedRow>[];
    // By hand, and not by calling itself: a branch may be very deep.
    final open = [(about, 0)];
    while (open.isNotEmpty) {
      final (id, n) = open.removeLast();
      final there = _under[id] ?? const <String>[];
      if (n >= there.length) continue;
      open.add((id, n + 1));
      final reply = _all[there[n]]!;
      if (reply.notShown != null && !_under.containsKey(reply.id)) continue;
      out.add(LookedRow(reply, open.length - 1));
      open.add((reply.id, 0));
    }
    return out;
  }
}
