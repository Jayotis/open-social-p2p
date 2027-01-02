/// What of a community's thread is on the screen (Doc 46, R3).
library;

import 'src/rust/api/osp.dart';

/// One line of a thread on the screen: a reply, or the place where the
/// answers that haven't been read yet go on.
class ThreadRow {
  const ThreadRow(CommunityReplyItem this.item, this.depth) : more = false;
  const ThreadRow.more(this.item, this.depth) : more = true;

  /// The reply. For [more], the one whose further answers are meant, or null
  /// for what the page is about.
  final CommunityReplyItem? item;

  /// How deep it is on the page: 0 answers what the page is about.
  final int depth;
  final bool more;
}

/// The replies read so far, each under what it answers, in the order she
/// chose. They come a page at a time, and what she writes herself is put in
/// its place among them at once, whatever hasn't been read yet.
class ThreadRows {
  ThreadRows({required this.top, required this.newest});

  /// What the page is about: a reply, or null for the post.
  final String? top;

  /// Newest first. The dates are those their authors signed.
  final bool newest;

  final _items = <String, CommunityReplyItem>{};

  /// What's under each, and under [top], in order.
  final _under = <String?, List<String>>{};

  /// The last answer of those read one after the other under each. The next
  /// page begins after it. Null if none has been read.
  final _readTo = <String?, CommunityReplyPlace?>{};

  /// Answers under each that aren't here, as far as known. Under [top] it
  /// says only whether there are any.
  final _left = <String?, int>{};

  bool get isEmpty => _items.isEmpty;
  bool holds(String id) => _items.containsKey(id);
  CommunityReplyItem? item(String id) => _items[id];
  Iterable<CommunityReplyItem> get items => _items.values;

  /// Answers under [id] that aren't here, as far as known.
  int left(String? id) => _left[id] ?? 0;

  /// After what the next page under [id] begins. Null for the first.
  CommunityReplyPlace? readTo(String? id) => _readTo[id];

  /// Adds a page of what's under [under], or under what the whole page is
  /// about.
  void take(CommunityThreadView page, {String? under}) {
    final key = under ?? top;
    final above = <String?>[key];
    final last = <String, CommunityReplyPlace>{};
    for (final r in page.replies) {
      above.length = r.depth + 1;
      final parent = above[r.depth];
      above.add(r.id);
      if (!holds(r.id)) _left[r.id] = r.answersLeft;
      if (parent != null && parent != key) {
        last[parent] = CommunityReplyPlace(ms: r.publishedMs, reply: r.id);
      }
      put(r, under: parent);
    }
    for (final MapEntry(key: id, value: place) in last.entries) {
      _readTo.putIfAbsent(id, () => place);
    }
    final came = page.replies.where((r) => r.depth == 0).length;
    _readTo[key] = page.next;
    _left[key] = page.next == null ? 0 : (left(key) - came).clamp(1, 1 << 30);
  }

  /// Puts [item] under [under] in its order, or takes its new state if it's
  /// here already.
  void put(CommunityReplyItem item, {String? under}) {
    final known = holds(item.id);
    _items[item.id] = item;
    if (known) return;
    final there = _under.putIfAbsent(under ?? top, () => []);
    var at = there.length;
    while (at > 0 && _before(item, _items[there[at - 1]]!)) {
      at--;
    }
    there.insert(at, item.id);
  }

  bool _before(CommunityReplyItem a, CommunityReplyItem b) {
    final byDate = a.publishedMs.compareTo(b.publishedMs);
    final by = byDate != 0 ? byDate : a.id.compareTo(b.id);
    return newest ? by > 0 : by < 0;
  }

  /// Gives those that are here their state as [now] has it.
  void update(Iterable<CommunityReplyItem> now) {
    for (final r in now) {
      if (holds(r.id)) _items[r.id] = r;
    }
  }

  /// Takes [id] away, with what's under it.
  void remove(String id) {
    for (final answer in [...?_under.remove(id)]) {
      remove(answer);
    }
    for (final MapEntry(key: under, value: ids) in _under.entries) {
      final at = ids.indexOf(id);
      if (at < 0) continue;
      if (_readTo[under]?.reply == id) {
        final before = at == 0 ? null : _items[ids[at - 1]]!;
        _readTo[under] = before == null
            ? null
            : CommunityReplyPlace(ms: before.publishedMs, reply: before.id);
      }
      ids.removeAt(at);
    }
    _items.remove(id);
    _readTo.remove(id);
    _left.remove(id);
  }

  /// All of them from the top down, without what's under those in
  /// [folded]. Where more answers go on, there's a line for that.
  List<ThreadRow> rows({Set<String> folded = const {}}) {
    final out = <ThreadRow>[];
    // By hand, and not by calling itself: a branch may be very deep.
    final open = [(top, 0)];
    while (open.isNotEmpty) {
      final (id, n) = open.removeLast();
      final there = _under[id] ?? const <String>[];
      if (left(id) > 0) {
        final to = _readTo[id];
        if (to == null ? n == 0 : n > 0 && there[n - 1] == to.reply) {
          out.add(ThreadRow.more(_items[id], open.length));
        }
      }
      if (n >= there.length) continue;
      final item = _items[there[n]]!;
      out.add(ThreadRow(item, open.length));
      open.add((id, n + 1));
      if (!folded.contains(item.id)) open.add((item.id, 0));
    }
    return out;
  }
}
