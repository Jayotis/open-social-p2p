import 'dart:async';

import 'package:flutter/material.dart';

import '../blocking.dart';
import '../community_membership.dart' show suggestedNowWords, suggestingWords;
import '../community_notes.dart';
import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../osp_codes.dart';
import '../report.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import '../thread_rows.dart';
import '../widgets/confirm.dart';
import '../widgets/emoji_sheet.dart';
import '../widgets/not_given.dart';
import '../widgets/person_avatar.dart';
import '../widgets/post_card.dart';
import '../widgets/reply_bar.dart';
import '../widgets/show_profile.dart';
import '../widgets/sky_bar.dart';
import '../widgets/while_seen.dart';
import 'community_screen.dart';
import 'profile_screen.dart';
import 'subscriptions_screen.dart';

/// How far she had seen a thread while it was open, told to her node once
/// she leaves it: what comes after is new the next time.
class ThreadLook {
  int? upto;

  Future<void> tell(HomeNode node, String community, String post) async {
    final seen = upto;
    if (seen == null) return;
    try {
      await node.app.communityThreadLooked(
        id: community,
        post: post,
        upto: seen,
      );
    } catch (_) {
      // What she saw shows as new once more, which does no harm.
    }
  }
}

/// Opens the thread [post] starts in [community], or what's under one reply
/// of it, and comes back once she has left it. [missing] says why [linked],
/// the reply a link named, doesn't show in it.
Future<void> openCommunityThread(
  BuildContext context,
  HomeNode node, {
  required String community,
  required String communityName,
  required String post,
  String? under,
  String? linked,
  String? missing,
}) async {
  final look = ThreadLook();
  await Navigator.of(context).push(
    MaterialPageRoute<void>(
      builder: (_) => CommunityThreadScreen(
        node: node,
        community: community,
        communityName: communityName,
        post: post,
        under: under,
        linked: linked,
        missing: missing,
        look: look,
      ),
    ),
  );
  // A page about one reply shows a part of the thread, and nothing of the
  // rest was seen on it.
  if (under == null) await look.tell(node, community, post);
}

/// Levels that are indented. What's under the last of them opens as a page
/// of its own.
const _levels = 4;

/// A thread of a community (Doc 46, R3): the post, its replies under what
/// they answer, and writing one. Read a page at a time, and never more than
/// that.
class CommunityThreadScreen extends StatefulWidget {
  const CommunityThreadScreen({
    super.key,
    required this.node,
    required this.community,
    required this.communityName,
    required this.post,
    required this.look,
    this.under,
    this.linked,
    this.missing,
  });

  final HomeNode node;
  final String community;
  final String communityName;
  final String post;

  /// Only what's under this reply, with what it answers at the top.
  final String? under;

  /// A reply that a link named and that wasn't here as the thread opened, and
  /// why: said over the replies, with *Look for more*, until it is.
  final String? linked;
  final String? missing;
  final ThreadLook look;

  @override
  State<CommunityThreadScreen> createState() => _CommunityThreadScreenState();
}

class _CommunityThreadScreenState extends State<CommunityThreadScreen> {
  final _scroll = ScrollController();

  /// What the first page said of the post and the thread. Its replies are in
  /// [_rows].
  CommunityThreadView? _view;

  /// When that was, if it's what the phone kept of an earlier look because
  /// the node can't be reached (Doc 46, R9).
  DateTime? _readAt;

  /// When the node last gave what's shown.
  DateTime? _seenAt;

  /// The phone said what it kept, or that it kept nothing.
  bool _lookedHere = false;
  late ThreadRows _rows = ThreadRows(top: widget.under, newest: false);
  bool _newest = false;
  bool _loading = false;
  String? _error;

  /// Replies whose answers are folded away, and those whose further
  /// answers are being read.
  final _folded = <String>{};
  final _reading = <String>{};

  /// The thread has something that isn't on the screen yet.
  bool _stale = false;

  bool _looking = false;
  String? _looked;

  /// What's said of the reply a link named. Null once it's here.
  late String? _missing = widget.missing;

  /// On a page about one reply: the others it stands under are shown too.
  bool _allAbove = false;

  /// The replies she may want to be taken to get a key.
  final _keys = <String, GlobalKey>{};
  String? _lastNew;

  /// What she's writing, and the reply she's answering. Null for the post,
  /// or for what the page is about.
  final _text = TextEditingController();
  final _focus = FocusNode();
  ({String id, String name})? _to;
  bool _sending = false;
  String? _refused;
  Timer? _keeping;

  /// What she sent last, until her node has said that it took it.
  Tried? _tried;

  /// The replies the thread had as what's on the screen was read, her own
  /// since then with them. The node's count is ahead of it once somebody
  /// else has written.
  int _counted = 0;

  /// Reactions on their way, by what they're on: the post is ''.
  final _reacting = <String>{};

  /// She's being told, this once, how others see her here.
  bool _tellSeenAs = false;

  /// Whom she followed or suggested from here. It holds for everything of
  /// theirs on the screen, also what isn't read again.
  final _done = <(String, String)>{};

  bool _did(String what, String identity) => _done.contains((what, identity));

  void _didAbout(String what, String identity) {
    if (mounted) setState(() => _done.add((what, identity)));
  }

  HomeNode get _node => widget.node;
  String get _me => _node.paired?.identity ?? '';

  @override
  void initState() {
    super.initState();
    final draft = _node.notes?.draft(
      widget.community,
      widget.post,
      widget.under,
    );
    if (draft != null) {
      _text.text = draft.text;
      if (draft.to != null) _to = (id: draft.to!, name: draft.name ?? '');
      _tried = draft.tried;
    }
    _text.addListener(_keepSoon);
    _load();
  }

  @override
  void dispose() {
    if (_keeping?.isActive ?? false) _keep();
    _keeping?.cancel();
    _text.dispose();
    _focus.dispose();
    _scroll.dispose();
    super.dispose();
  }

  /// Keeps what she's writing on the phone, a moment after she paused.
  void _keepSoon() {
    _keeping?.cancel();
    _keeping = Timer(const Duration(milliseconds: 400), _keep);
  }

  void _keep() => _node.notes?.keep(
    widget.community,
    widget.post,
    widget.under,
    ReplyDraft(text: _text.text, to: _to?.id, name: _to?.name, tried: _tried),
  );

  Future<CommunityThreadView> _read({
    String? under,
    CommunityReplyPlace? after,
    bool? newest,
    bool keep = false,
  }) => _node.app.communityThread(
    id: widget.community,
    post: widget.post,
    under: under ?? widget.under,
    newest: newest ?? _newest,
    after: after,
    // In the order the thread opens with.
    keep: keep && !_newest,
  );

  Future<void> _load() async {
    if (_loading) return;
    setState(() => _loading = true);
    final newest = _newest;
    // At once: finding that it doesn't answer can take a while.
    if (!_online) await _fromPhone();
    if (mounted) setState(() => _lookedHere = true);
    try {
      final view = await _read(keep: true);
      await _node.heard();
      if (!mounted || newest != _newest) return;
      setState(() {
        _view = view;
        _rows = ThreadRows(top: widget.under, newest: newest)..take(view);
        widget.look.upto = view.upto;
        _counted = view.post.replies;
        _stale = false;
        _readAt = null;
        _seenAt = DateTime.now();
        _error = null;
      });
    } catch (e) {
      // What was kept from before says so itself.
      if (!mounted || !_online && await _fromPhone()) return;
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  /// Shows what the phone kept of this thread, if nothing newer is on the
  /// screen. Whether it is.
  Future<bool> _fromPhone() async {
    if (_readAt != null) return true;
    if (widget.under != null || _view != null || _newest) return false;
    final kept = await _node.app.savedCommunityThread(
      id: widget.community,
      post: widget.post,
    );
    if (kept == null || !mounted) return false;
    setState(() {
      _view = kept.view;
      _rows = ThreadRows(top: null, newest: false)..take(kept.view);
      _readAt = at(kept.readMs);
      _error = null;
    });
    return true;
  }

  /// The further answers under [id], or under what the page is about.
  Future<void> _more(String? id) async {
    final key = id ?? '';
    if (!_reading.add(key)) return;
    setState(() {});
    final rows = _rows;
    try {
      final view = await _read(
        under: id,
        after: rows.readTo(id ?? widget.under),
      );
      if (!mounted || !identical(rows, _rows)) return;
      setState(() => rows.take(view, under: id));
    } catch (e) {
      _say("Couldn't ask your node: ${describeError(e)}");
    } finally {
      _reading.remove(key);
      if (mounted) setState(() {});
    }
  }

  void _say(String words) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(words)));
  }

  /// Brings what's on the screen up to date where it stands. Replies that
  /// aren't here yet move nothing: a button shows them.
  Future<void> _refresh() async {
    if (_view == null || _loading || _readAt != null) return _load();
    final rows = _rows;
    final CommunityThreadView view;
    try {
      view = await _read(keep: true);
      await _node.heard();
    } catch (_) {
      return;
    }
    if (!mounted || !identical(rows, _rows)) return;
    // The first ones come by themselves: nothing is there to be moved.
    if (rows.isEmpty && view.replies.isNotEmpty) return _load();
    setState(() {
      _seenAt = DateTime.now();
      _stale =
          view.post.replies != _counted ||
          view.replies.any((r) => !rows.holds(r.id));
      rows.update(view.replies);
      // The counts beside the post stay those of what's on the screen.
      _view = _stale ? _with(_view!, may: view.may) : view;
    });
    // Hers that another node may have picked up since, and that the first
    // page doesn't reach.
    final read = view.replies.map((r) => r.id).toSet();
    final waiting = {
      for (final r in rows.items)
        if (r.waiting && !read.contains(r.id)) r.parent,
    };
    for (final parent in waiting.take(3)) {
      await _again(parent);
    }
    await _findLinked();
  }

  /// [v] with other parts.
  static CommunityThreadView _with(
    CommunityThreadView v, {
    CommunityPostItem? post,
    List<CommunityReaction>? reactions,
    int? otherReactions,
    List<CommunityReplyItem>? above,
    CommunityThreadReading? reading,
    CommunityMayReply? may,
  }) => CommunityThreadView(
    post: post ?? v.post,
    reactions: reactions ?? v.reactions,
    otherReactions: otherReactions ?? v.otherReactions,
    above: above ?? v.above,
    aboveMore: v.aboveMore,
    replies: v.replies,
    next: v.next,
    reading: reading ?? v.reading,
    upto: v.upto,
    may: may ?? v.may,
  );

  /// Reads again what she wrote under [parent], or under what the page is
  /// about: how it stands now with its reactions, and [added], her own new
  /// reply. Nothing else that came is put on the screen.
  Future<void> _again(String? parent, {String? added}) async {
    final rows = _rows;
    final CommunityThreadView now;
    try {
      // Newest first, whatever her order: hers is among the newest.
      now = await _read(under: parent, newest: true);
    } catch (_) {
      // The next look brings it.
      return;
    }
    if (!mounted || !identical(rows, _rows) || _view == null) return;
    setState(() {
      final onPage = parent == null || parent == widget.under;
      rows.update([...now.replies, ...now.above]);
      for (final r in now.replies) {
        if (r.id == added && !rows.holds(r.id)) {
          rows.put(r, under: onPage ? widget.under : parent);
          _counted++;
        }
      }
      _view = _with(
        _view!,
        post: now.post,
        reactions: now.reactions,
        otherReactions: now.otherReactions,
        above: [
          for (final r in _view!.above)
            now.above.where((a) => a.id == r.id).firstOrNull ?? r,
        ],
        reading: now.reading,
        may: now.may,
      );
    });
  }

  /// Whether the reply a link named is here by now: a look brought it, or a
  /// round of her node's.
  Future<void> _findLinked() async {
    final linked = widget.linked;
    if (_missing == null || linked == null) return;
    try {
      await _read(under: linked);
    } catch (_) {
      // Not yet.
      return;
    }
    if (mounted) setState(() => _missing = null);
  }

  Future<void> _lookForMore() async {
    setState(() {
      _looking = true;
      _looked = null;
    });
    String said;
    try {
      said = lookedWords(
        await _node.app.communityLookForMore(
          id: widget.community,
          post: widget.post,
        ),
      );
    } catch (e) {
      said = "Couldn't look just now: ${describeError(e)}";
    }
    if (!mounted) return;
    setState(() {
      _looking = false;
      _looked = said;
    });
    await _load();
    await _findLinked();
  }

  void _order(bool newest) {
    if (newest == _newest) return;
    setState(() {
      _newest = newest;
      _view = null;
      _rows = ThreadRows(top: widget.under, newest: newest);
      _loading = false;
    });
    _load();
  }

  /// Goes to the next reply that came since she last looked, after the
  /// last one this brought her to.
  Future<void> _toNextNew() async {
    final fresh = [
      for (final r in _rows.rows())
        if (!r.more && r.item!.isNew) r.item!.id,
    ];
    if (fresh.isEmpty) return;
    final at = _lastNew == null ? -1 : fresh.indexOf(_lastNew!);
    _lastNew = fresh[(at + 1) % fresh.length];
    await _goTo(_lastNew!);
  }

  /// Unfolds what a reply stands under, and scrolls to it. Only what's near
  /// the screen is built, so it goes down by a screen at a time until the
  /// reply is, and once more from the top.
  Future<void> _goTo(String id) async {
    if (!_scroll.hasClients) return;
    setState(() {
      for (var up = _rows.item(id)?.parent; up != null;) {
        _folded.remove(up);
        up = _rows.item(up)?.parent;
      }
      _keys.putIfAbsent(id, GlobalKey.new);
    });
    var again = false;
    for (var i = 0; i < 1000; i++) {
      await WidgetsBinding.instance.endOfFrame;
      if (!mounted) return;
      final there = _keys[id]?.currentContext;
      if (there != null && there.mounted) {
        await Scrollable.ensureVisible(
          there,
          duration: Motion.medium,
          alignment: 0.2,
        );
        return;
      }
      final p = _scroll.position;
      if (p.pixels < p.maxScrollExtent) {
        _scroll.jumpTo(
          (p.pixels + p.viewportDimension * 0.8).clamp(0, p.maxScrollExtent),
        );
      } else if (!again) {
        again = true;
        _scroll.jumpTo(0);
      } else {
        return;
      }
    }
  }

  void _answer(CommunityReplyItem? item) {
    setState(() {
      _to = item == null ? null : (id: item.id, name: item.author);
      _refused = null;
    });
    _keepSoon();
    if (item != null) _focus.requestFocus();
  }

  /// Asks whether her profile goes with what she writes here, and tells her
  /// node. Whether she answered.
  Future<bool> _askProfile() async {
    final show = await askShowProfile(
      context,
      community: widget.communityName,
      identity: _me,
    );
    if (show == null) return false;
    await _node.app.communityShowProfile(id: widget.community, shown: show);
    return true;
  }

  /// Sends what's in the field. It stays there unless her node took it.
  Future<void> _send() async {
    final text = _text.text.trim();
    final view = _view;
    if (text.isEmpty || view == null || _sending) return;
    setState(() => _refused = null);
    final to = _to?.id;
    String? id;
    try {
      // Before her first written reply here she says whether her profile
      // goes with it. A reaction asks nothing, and gives nothing away.
      if (view.may.profile == CommunityShowsProfile.notAsked &&
          !_node.app.communityOneEmoji(text: text)) {
        if (!await _askProfile()) return;
        if (!mounted) return;
      }
      setState(() => _sending = true);
      // The same words to the same one are the same reply: her node may
      // have signed it before, and only its answer was lost.
      if (_tried?.text != text || _tried?.to != to) {
        _tried = (text: text, to: to, salt: _node.app.communityNewSalt());
        _keep();
      }
      final salt = _tried!.salt;
      try {
        id = await _sent(to, text, salt);
      } catch (_) {
        // Over a new connection, in case that one broke.
        id = await _sent(to, text, salt);
      }
    } catch (e) {
      _refused = "Couldn't send it: ${describeError(e)}";
    } finally {
      if (mounted) setState(() => _sending = false);
    }
    if (!mounted) {
      // She left before the answer came.
      if (id != null) {
        _node.notes?.sent(widget.community, widget.post, widget.under, text);
      }
      return;
    }
    if (id == null) {
      // What her node said may be new to the screen: it's closed, say.
      await _refresh();
      return;
    }
    // What she has gone on writing meanwhile stays, and to whom.
    final done = _text.text.trim() == text;
    setState(() {
      _tried = null;
      if (done) _text.clear();
      if (done && _to?.id == to) _to = null;
    });
    _keep();
    // The keyboard would come back over what she's being shown.
    if (done) _focus.unfocus();
    if (to != null && !_rows.holds(to)) {
      // What it answers is further on than she has read.
      return _openThread(to);
    }
    await _again(to, added: id);
    if (_rows.holds(id)) await _goTo(id);
  }

  /// Her node's answer to a reply: its ID, or null with the reason in
  /// [_refused].
  Future<String?> _sent(String? to, String text, String salt) async {
    final sent = await _node.app.communityReply(
      id: widget.community,
      post: widget.post,
      parent: to ?? widget.under,
      text: text,
      salt: salt,
    );
    if (sent.id == null) {
      _refused = refusedWords(
        sent.whyNot ?? CommunityNoReply.unknown,
        community: widget.communityName,
        aDay: _view?.may.aDay ?? 0,
        againMs: sent.againMs,
      );
    }
    return sent.id;
  }

  /// Adds her [emoji] to the post, or to the reply [on], or takes hers back.
  Future<void> _react(String? on, String emoji, {String? own}) async {
    final key = on ?? '';
    if (!_reacting.add(key)) return;
    setState(() => _refused = null);
    try {
      if (own != null) {
        await _node.app.communityDeleteReply(id: widget.community, reply: own);
      } else {
        final id = await _sent(on, emoji, _node.app.communityNewSalt());
        if (id != null &&
            _view?.may.profile == CommunityShowsProfile.notAsked &&
            !(_node.notes?.wasTold(widget.community) ?? true)) {
          _node.notes?.told(widget.community);
          _tellSeenAs = true;
        }
      }
      await _again(on);
    } catch (e) {
      _say("Couldn't reach your node: ${describeError(e)}");
    } finally {
      _reacting.remove(key);
      if (mounted) setState(() {});
    }
  }

  Future<void> _addReaction(String? on) async {
    // Or the keyboard would be back with the field once she has chosen.
    _focus.unfocus();
    final emoji = await chooseEmoji(
      context,
      oneEmoji: (text) => _node.app.communityOneEmoji(text: text),
    );
    if (emoji != null && mounted) await _react(on, emoji);
  }

  Future<void> _delete(CommunityReplyItem item) async {
    if (!await _sure(
      title: 'Delete your reply?',
      body: deleteReplyWords,
      yes: 'Delete',
    )) {
      return;
    }
    try {
      await _node.app.communityDeleteReply(
        id: widget.community,
        reply: item.id,
      );
    } catch (e) {
      _say("Couldn't delete it: ${describeError(e)}");
      return;
    }
    if (!mounted) return;
    if (item.id == widget.under) return _load();
    setState(() => _counted--);
    // What's under it, a reaction too, stays under a line in its place.
    if (item.answers > 0 || item.reactions.isNotEmpty) {
      return _again(item.id);
    }
    setState(() => _rows.remove(item.id));
    await _again(item.parent);
  }

  /// Shares a link to the thread, or to [item] in it.
  Future<void> _share([CommunityReplyItem? item]) => shareInCommunity(
    context,
    _node,
    community: widget.community,
    name: widget.communityName,
    post: widget.post,
    reply: item?.id,
    text: item == null ? _view?.post.post?.text : item.text,
  );

  /// Closes the thread, or opens it again.
  Future<void> _close(bool close) async {
    if (!await _sure(
      title: close ? 'Close this thread?' : 'Reopen this thread?',
      body: close ? closeThreadWords : reopenThreadWords,
      yes: close ? 'Close' : 'Reopen',
    )) {
      return;
    }
    try {
      await _node.app.communityCloseThread(
        id: widget.community,
        post: widget.post,
        closed: close,
      );
    } catch (e) {
      _say("Couldn't ${close ? 'close' : 'reopen'} it: ${describeError(e)}");
      return;
    }
    if (mounted) await _load();
  }

  Future<bool> _sure({
    required String title,
    required String body,
    required String yes,
  }) async =>
      await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(title),
          content: Text(body),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(yes),
            ),
          ],
        ),
      ) ??
      false;

  bool get _online => _node.reachability == Reachability.online;

  /// She can write and react here now. The bar says why if she can't.
  bool _open(CommunityThreadView view) =>
      _online && noFieldWords(view.post, view.may) == null;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _node,
    builder: (context, _) => _page(context),
  );

  Widget _page(BuildContext context) {
    final view = _view;
    final fresh = _rows.items.where((r) => r.isNew).length;
    return Scaffold(
      appBar: SkyBar(
        AppBar(
          title: InkWell(
            onTap: () => Navigator.of(context).push(
              MaterialPageRoute<void>(
                builder: (_) => CommunityScreen(
                  node: _node,
                  id: widget.community,
                  name: widget.communityName,
                ),
              ),
            ),
            child: Text(widget.communityName),
          ),
          actions: [
            IconButton(
              tooltip: 'Share',
              icon: const Icon(Icons.share_outlined),
              onPressed: _online && view != null && view.post.notShown == null
                  ? () => _share(
                      widget.under == null
                          ? null
                          : view.above
                                .where((r) => r.id == widget.under)
                                .firstOrNull,
                    )
                  : null,
            ),
            PopupMenuButton<bool>(
              initialValue: _newest,
              onSelected: _order,
              tooltip: 'Order of replies',
              icon: const Icon(Icons.swap_vert),
              itemBuilder: (_) => const [
                PopupMenuItem(
                  value: false,
                  child: Text('Oldest replies first'),
                ),
                PopupMenuItem(value: true, child: Text('Newest replies first')),
              ],
            ),
            if (view != null && view.may.close)
              PopupMenuButton<bool>(
                tooltip: 'More about this thread',
                enabled: _online,
                onSelected: _close,
                itemBuilder: (_) => [
                  if (view.post.closedMs == null)
                    const PopupMenuItem(
                      value: true,
                      child: Text('Close this thread'),
                    )
                  else
                    const PopupMenuItem(
                      value: false,
                      child: Text('Reopen this thread'),
                    ),
                ],
              ),
          ],
        ),
      ),
      body: WhileSeen(
        read: _refresh,
        child: view == null
            ? _waiting()
            : LayoutBuilder(
                builder: (context, room) => Column(
                  children: [
                    if (_stale)
                      Padding(
                        padding: const EdgeInsets.all(Space.s),
                        child: FilledButton(
                          onPressed: _load,
                          child: const Text('Show new replies'),
                        ),
                      ),
                    Expanded(
                      child: Stack(
                        children: [
                          _thread(context, view),
                          if (fresh > 0)
                            PositionedDirectional(
                              end: Space.m,
                              bottom: Space.m,
                              child: FloatingActionButton.extended(
                                onPressed: _toNextNew,
                                icon: const Icon(Icons.arrow_downward),
                                label: Text('$fresh new'),
                                tooltip: 'Go to the next new reply',
                              ),
                            ),
                        ],
                      ),
                    ),
                    _bar(context, view, room.maxHeight * 0.7),
                  ],
                ),
              ),
      ),
    );
  }

  /// Where she writes, or why she can't. With large letters, or the phone on
  /// its side, it takes no more than most of the page, and scrolls: the
  /// field is at its end.
  Widget _bar(BuildContext context, CommunityThreadView view, double most) {
    final scheme = Theme.of(context).colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: scheme.surfaceContainerLow,
        border: Border(top: BorderSide(color: scheme.outlineVariant)),
      ),
      child: SafeArea(
        top: false,
        child: ConstrainedBox(
          constraints: BoxConstraints(maxHeight: most),
          child: SingleChildScrollView(
            reverse: true,
            // The field goes once she has no words in it.
            child: ListenableBuilder(
              listenable: _text,
              builder: (context, _) => _inBar(context, view),
            ),
          ),
        ),
      ),
    );
  }

  Widget _inBar(BuildContext context, CommunityThreadView view) {
    final closed = noFieldWords(view.post, view.may);
    final to = _to;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_tellSeenAs)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.s, 0, 0),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.only(top: Space.s),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(seenAsWords(_me)),
                        TextButton(
                          style: TextButton.styleFrom(padding: EdgeInsets.zero),
                          onPressed: _online ? _showFromNote : null,
                          child: const Text('Show who you are here'),
                        ),
                      ],
                    ),
                  ),
                ),
                IconButton(
                  tooltip: 'Put this away',
                  onPressed: () => setState(() => _tellSeenAs = false),
                  icon: const Icon(Icons.close, size: 18),
                ),
              ],
            ),
          ),
        if (closed != null && _text.text.trim().isEmpty)
          Padding(
            padding: const EdgeInsets.all(Space.m),
            child: Row(
              children: [
                Expanded(child: Text(closed)),
                if (!view.may.active)
                  TextButton(
                    onPressed: () => Navigator.of(context).push(
                      MaterialPageRoute<void>(
                        builder: (_) => SubscriptionScreen(
                          communities: _node.communities,
                          id: widget.community,
                        ),
                      ),
                    ),
                    child: const Text('Open it'),
                  ),
              ],
            ),
          )
        else
          ReplyBar(
            text: _text,
            focus: _focus,
            hint: _hint(view),
            textOpen: view.may.text,
            emojiOnly: (text) => _node.app.communityEmojiReply(text: text),
            online: _online,
            sending: _sending,
            blocked: closed,
            onSend: _send,
            answering: to == null
                ? null
                : 'Answering ${[to.name, ?_rows.item(to.id)?.text].join(': ')}',
            onNotAnswering: () => _answer(null),
            refused: _refused == closed ? null : _refused,
          ),
      ],
    );
  }

  String _hint(CommunityThreadView view) {
    final what = view.may.text ? 'Reply' : 'Reply with emoji';
    final above = view.above.lastOrNull;
    final name = above == null
        ? view.post.notShown == null
              ? view.post.author
              : null
        : above.notShown == null
        ? above.author
        : null;
    return _to != null || name == null ? what : '$what to $name';
  }

  Future<void> _showFromNote() async {
    try {
      if (!await _askProfile()) return;
    } catch (e) {
      _say("Couldn't reach your node: ${describeError(e)}");
      return;
    }
    if (!mounted) return;
    setState(() => _tellSeenAs = false);
    await _again(null);
  }

  Widget _waiting() => NotGiven(
    node: _node,
    error: _error,
    onAgain: _load,
    looking: !_lookedHere,
  );

  Widget _thread(BuildContext context, CommunityThreadView view) {
    final rows = _rows.rows(folded: _folded);
    return RefreshIndicator(
      onRefresh: _load,
      child: ListView.builder(
        controller: _scroll,
        physics: const AlwaysScrollableScrollPhysics(),
        // Room for the button over the last reply.
        padding: const EdgeInsets.only(bottom: 80),
        itemCount: rows.length + 2,
        itemBuilder: (context, i) {
          if (i == 0) return _top(context, view);
          if (i <= rows.length) return _line(context, view, rows[i - 1]);
          return _error == null
              ? const SizedBox.shrink()
              : Padding(
                  padding: const EdgeInsets.all(Space.m),
                  child: Text("Couldn't ask your node: $_error"),
                );
        },
      ),
    );
  }

  /// The reactions on the post, or on the reply [on], and what she can do
  /// about it.
  Widget _actions(
    CommunityThreadView view,
    String? on,
    List<CommunityReaction> reactions,
    int others,
    VoidCallback onReply,
  ) {
    final idle = !_reacting.contains(on ?? '');
    final open = _open(view) && idle;
    return ReactionRow(
      reactions: reactions,
      others: others,
      onReact: (emoji, own) => _react(on, emoji, own: own),
      // Also in a closed thread, or with the day's replies used up.
      mayTakeBack: _online && idle,
      onAdd: view.post.closedMs != null ? null : () => _addReaction(on),
      onReply: view.post.closedMs != null ? null : onReply,
      enabled: open,
    );
  }

  Widget _top(BuildContext context, CommunityThreadView view) {
    final theme = Theme.of(context);
    final p = view.post;
    final lines = [?_missing, ...readingWords(view.reading)];
    final lookForMore =
        _online && (view.reading.lookForMore || _missing != null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ReadBefore(
          node: _node,
          kept: _readAt,
          seen: _seenAt,
          padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 0),
        ),
        if (widget.under == null)
          _PostHead(
            node: _node,
            item: p,
            onBlocked: _load,
            onChanged: _refresh,
            onDone: _didAbout,
            canFollow: p.canFollow && !_did('follow', p.authorIdentity),
            canSuggest: p.canSuggest && !_did('suggest', p.authorIdentity),
          )
        else
          _postLine(context, p),
        // What stands in for a post takes no reactions: they'd be on words
        // nobody can read.
        if (widget.under == null && p.notShown == null)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: Space.m),
            child: _actions(
              view,
              null,
              view.reactions,
              view.otherReactions,
              () {
                _answer(null);
                _focus.requestFocus();
              },
            ),
          ),
        if (_missing == null && widget.missing != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 0),
            child: Align(
              alignment: AlignmentDirectional.centerStart,
              child: FilledButton.tonal(
                onPressed: () => _openThread(widget.linked),
                child: const Text('Show the reply from the link'),
              ),
            ),
          ),
        if (lines.isNotEmpty || lookForMore || _looked != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 0),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final line in lines)
                  Text(line, style: theme.textTheme.bodySmall),
                if (_looked != null)
                  Padding(
                    padding: const EdgeInsets.only(top: Space.xs),
                    child: Text(_looked!, style: theme.textTheme.bodyMedium),
                  ),
                if (lookForMore)
                  TextButton(
                    onPressed: _looking ? null : _lookForMore,
                    child: Text(_looking ? 'Looking…' : 'Look for more'),
                  ),
              ],
            ),
          ),
        const Divider(height: Space.l),
        if (view.above.isNotEmpty) ...[
          if (view.above.length > 1 && !_allAbove)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: Space.s),
              child: Align(
                alignment: Alignment.centerLeft,
                child: TextButton(
                  onPressed: () => setState(() => _allAbove = true),
                  child: Text(
                    aboveWords(view.above.length - 1, more: view.aboveMore),
                  ),
                ),
              ),
            ),
          // What's above the first of them is on a page about that one.
          if (view.aboveMore && _allAbove)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: Space.s),
              child: Align(
                alignment: Alignment.centerLeft,
                child: TextButton(
                  onPressed: () => _openThread(view.above.first.id),
                  child: Text(aboveWords(0, more: true)),
                ),
              ),
            ),
          for (final r in _allAbove ? view.above : [view.above.last])
            _tile(view, r, depth: 0),
          const Divider(),
        ],
        if (_rows.isEmpty && !_loading)
          Padding(
            padding: const EdgeInsets.all(Space.m),
            child: Text(
              view.above.isEmpty
                  ? repliesWords(p)
                  : 'Nothing under this reply on your node.',
            ),
          ),
      ],
    );
  }

  /// The post, on a page about one of its replies.
  Widget _postLine(BuildContext context, CommunityPostItem p) {
    final gone = postGoneWords(p);
    final text = p.post?.text ?? '';
    return ListTile(
      leading: gone == null
          ? PersonAvatar(
              node: _node,
              name: p.author,
              identity: p.authorIdentity,
              picture: p.post?.authorPicture,
              radius: 18,
            )
          : const Icon(Icons.forum_outlined),
      title: Text(
        gone ?? (text.isEmpty ? p.author : text),
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
      ),
      subtitle: const Text('See the whole thread'),
      trailing: const Icon(Icons.chevron_right),
      onTap: _openThread,
    );
  }

  /// The whole thread, or what's under one reply, on a page of its own.
  Future<void> _openThread([String? under]) => openCommunityThread(
    context,
    _node,
    community: widget.community,
    communityName: widget.communityName,
    post: widget.post,
    under: under,
  );

  Widget _tile(
    CommunityThreadView view,
    CommunityReplyItem r, {
    required int depth,
    bool folded = false,
    VoidCallback? onFold,
  }) => CommunityReplyTile(
    node: _node,
    item: r,
    depth: depth,
    answers: r.answers,
    folded: folded,
    onFold: onFold,
    community: widget.community,
    communityName: widget.communityName,
    onBlocked: _load,
    onChanged: _refresh,
    onDone: _didAbout,
    canFollow: r.canFollow && !_did('follow', r.authorIdentity),
    canSuggest: r.canSuggest && !_did('suggest', r.authorIdentity),
    onDelete: _online ? () => _delete(r) : null,
    onShare: _online ? () => _share(r) : null,
    actions: r.notShown != null
        ? null
        : _actions(view, r.id, r.reactions, r.otherReactions, () => _answer(r)),
  );

  Widget _line(BuildContext context, CommunityThreadView view, ThreadRow row) {
    if (row.more) return _further(row);
    final r = row.item!;
    final folded = _folded.contains(r.id);
    return KeyedSubtree(
      key: r.isNew || _keys.containsKey(r.id)
          ? _keys.putIfAbsent(r.id, GlobalKey.new)
          : ValueKey(r.id),
      child: _tile(
        view,
        r,
        depth: row.depth,
        folded: folded,
        onFold: r.answers == 0
            ? null
            : () => setState(
                () => folded ? _folded.remove(r.id) : _folded.add(r.id),
              ),
      ),
    );
  }

  /// Where the answers that aren't on the screen go on.
  Widget _further(ThreadRow row) {
    final id = row.item?.id;
    if (id == null || id == widget.under) {
      return Padding(
        padding: const EdgeInsets.all(Space.m),
        child: Center(
          child: OutlinedButton(
            onPressed: _reading.contains('') || !_online
                ? null
                : () => _more(null),
            child: const Text('More replies'),
          ),
        ),
      );
    }
    final deep = row.depth >= _levels;
    return Padding(
      padding: EdgeInsets.only(left: Space.s + row.depth * _step),
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        child: TextButton(
          onPressed: _reading.contains(id) || !_online
              ? null
              : () => deep ? _openThread(id) : _more(id),
          child: Text(
            deep ? 'Continue this thread' : moreWords(_rows.left(id)),
          ),
        ),
      ),
    );
  }
}

const _step = 16.0;

/// The post a thread starts from, whole, or what stands in for it.
class _PostHead extends StatelessWidget {
  const _PostHead({
    required this.node,
    required this.item,
    required this.onBlocked,
    required this.onChanged,
    required this.onDone,
    required this.canFollow,
    required this.canSuggest,
  });

  final HomeNode node;
  final CommunityPostItem item;

  /// What she can do about its author now.
  final bool canFollow;
  final bool canSuggest;
  final void Function(String what, String identity) onDone;

  /// She blocked its author.
  final VoidCallback onBlocked;

  /// She did something else about them, which changes what she can do.
  final VoidCallback onChanged;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final post = item.post;
    final gone = postGoneWords(item);
    if (gone != null || post == null) {
      return Padding(
        padding: const EdgeInsets.all(Space.m),
        child: Text(
          gone ?? '',
          style: theme.textTheme.bodyLarge?.copyWith(
            fontStyle: FontStyle.italic,
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      );
    }
    final own = item.authorIdentity == node.paired?.identity;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.xs, 0),
          child: Row(
            children: [
              Expanded(
                child: InkWell(
                  // Somebody who hasn't shown who they are has none to open.
                  onTap: !own && !item.hasProfile
                      ? null
                      : () async {
                          final blocked = await openProfile(
                            context,
                            node,
                            identity: item.authorIdentity,
                            name: item.author,
                            community: own ? null : item.community,
                          );
                          blocked ? onBlocked() : onChanged();
                        },
                  child: Row(
                    children: [
                      PersonAvatar(
                        node: node,
                        name: item.author,
                        identity: item.authorIdentity,
                        picture: post.authorPicture,
                        radius: 18,
                      ),
                      const SizedBox(width: Space.s + 4),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              item.author,
                              style: theme.textTheme.titleSmall,
                              overflow: TextOverflow.ellipsis,
                            ),
                            Text(
                              [
                                formatAgo(at(item.placedMs)),
                                if (!item.confirmed) 'not confirmed yet',
                              ].join(' · '),
                              style: theme.textTheme.bodySmall,
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              if (!own)
                _PersonMenu(
                  node: node,
                  community: item.community,
                  communityName: item.communityName,
                  identity: item.authorIdentity,
                  name: item.author,
                  hasProfile: item.hasProfile,
                  canFollow: canFollow,
                  canSuggest: canSuggest,
                  onDone: onDone,
                  onReport: () => openReport(reportUri(post: item.id)),
                  onBlocked: onBlocked,
                  onChanged: onChanged,
                ),
            ],
          ),
        ),
        if (post.text.isNotEmpty)
          Padding(
            padding: const EdgeInsets.all(Space.m),
            child: SelectionArea(
              child: Text(post.text, style: theme.textTheme.bodyLarge),
            ),
          ),
        for (final media in post.media)
          MediaTile(
            node: node,
            post: post,
            media: media,
            community: item.community,
          ),
      ],
    );
  }
}

/// One reply, where it stands in its thread.
class CommunityReplyTile extends StatelessWidget {
  const CommunityReplyTile({
    super.key,
    required this.node,
    required this.item,
    required this.depth,
    required this.answers,
    required this.folded,
    required this.onFold,
    required this.community,
    required this.communityName,
    this.onBlocked,
    this.onChanged,
    this.onDone,
    this.canFollow = false,
    this.canSuggest = false,
    this.onDelete,
    this.onShare,
    this.actions,
  });

  final HomeNode node;
  final CommunityReplyItem item;
  final String community;
  final String communityName;
  final int depth;

  /// Answers under it, said when they're folded away.
  final int? answers;
  final bool folded;

  /// Folds and unfolds what's under it. Null if there's nothing.
  final VoidCallback? onFold;

  /// She blocked its author, so what's on the screen has changed.
  final VoidCallback? onBlocked;

  /// She did something else about them, which changes what she can do.
  final VoidCallback? onChanged;
  final void Function(String what, String identity)? onDone;

  /// What she can do about its author now.
  final bool canFollow;
  final bool canSuggest;

  /// Takes her own back. Null while her node can't be reached.
  final VoidCallback? onDelete;

  /// Shares a link to it. Null while her node can't be reached.
  final VoidCallback? onShare;

  /// The reactions on it, and what she can do about it. Null for one that
  /// isn't shown.
  final Widget? actions;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final gone = replyGoneWords(item);
    return Padding(
      padding: EdgeInsets.fromLTRB(
        Space.m + depth * _step,
        Space.xs,
        Space.xs,
        Space.xs,
      ),
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: Border(
            left: depth == 0
                ? BorderSide.none
                : BorderSide(color: theme.colorScheme.outlineVariant, width: 2),
          ),
        ),
        child: Padding(
          padding: EdgeInsets.only(left: depth == 0 ? 0 : Space.s),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                container: true,
                label: 'Level ${depth + 1}',
                hint: onFold == null
                    ? null
                    : folded
                    ? 'Shows its replies'
                    : 'Folds its replies away',
                child: Row(
                  children: [
                    Expanded(
                      child: InkWell(
                        onTap: onFold,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            vertical: Space.s,
                          ),
                          child: Row(
                            children: [
                              if (gone == null) ...[
                                PersonAvatar(
                                  node: node,
                                  name: item.author,
                                  identity: item.authorIdentity,
                                  picture: item.authorPicture,
                                  radius: 12,
                                ),
                                const SizedBox(width: Space.s),
                              ],
                              Flexible(
                                child: Text(
                                  gone ?? item.author,
                                  style: gone == null
                                      ? theme.textTheme.labelLarge
                                      : quiet?.copyWith(
                                          fontStyle: FontStyle.italic,
                                        ),
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                              Text(
                                '  ·  ${formatAgo(at(item.publishedMs))}',
                                style: quiet,
                              ),
                              if (item.isNew) ...[
                                const SizedBox(width: Space.s),
                                Text(
                                  'New',
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    color: theme.colorScheme.primary,
                                    fontWeight: FontWeight.bold,
                                  ),
                                ),
                              ],
                              if (folded) ...[
                                const SizedBox(width: Space.s),
                                Text('+${answers ?? ''}', style: quiet),
                              ],
                            ],
                          ),
                        ),
                      ),
                    ),
                    if (gone == null && item.own)
                      PopupMenuButton<void>(
                        tooltip: 'More about your reply',
                        icon: const Icon(Icons.more_horiz, size: 20),
                        itemBuilder: (_) => [
                          PopupMenuItem(
                            enabled: onShare != null,
                            onTap: onShare,
                            child: const Text('Share'),
                          ),
                          PopupMenuItem(
                            enabled: onDelete != null,
                            onTap: onDelete,
                            child: const Text('Delete'),
                          ),
                        ],
                      )
                    else if (gone == null)
                      _PersonMenu(
                        node: node,
                        community: community,
                        communityName: communityName,
                        identity: item.authorIdentity,
                        name: item.author,
                        hasProfile: item.hasProfile,
                        canFollow: canFollow,
                        canSuggest: canSuggest,
                        onDone: onDone,
                        onReport: () => openReport(reportUri(reply: item.id)),
                        onBlocked: onBlocked,
                        onChanged: onChanged,
                        onShare: onShare,
                      ),
                  ],
                ),
              ),
              if (item.text != null)
                Padding(
                  padding: const EdgeInsets.only(right: Space.m),
                  child: SelectionArea(child: Text(item.text!)),
                ),
              if (item.waiting)
                Padding(
                  padding: const EdgeInsets.only(top: Space.xs),
                  child: Text(waitingWords, style: quiet),
                ),
              ?actions,
            ],
          ),
        ),
      ),
    );
  }
}

/// What can be done about somebody whose words she reads in a community (Doc
/// 46, R3). Looking at their profile and following them, where they show who
/// they are; suggesting them as a Writer, where she's a member and they're a
/// Reader; blocking them; and reporting what they wrote to the project, which
/// never goes through the network.
class _PersonMenu extends StatelessWidget {
  const _PersonMenu({
    required this.node,
    required this.community,
    required this.communityName,
    required this.identity,
    required this.name,
    required this.hasProfile,
    required this.canFollow,
    required this.canSuggest,
    required this.onReport,
    this.onBlocked,
    this.onChanged,
    this.onDone,
    this.onShare,
  });

  final HomeNode node;
  final String community;
  final String communityName;
  final String identity;
  final String name;
  final bool hasProfile;
  final bool canFollow;
  final bool canSuggest;
  final VoidCallback onReport;
  final VoidCallback? onBlocked;
  final VoidCallback? onChanged;

  /// She followed or suggested them: `follow` or `suggest`, and whom.
  final void Function(String what, String identity)? onDone;

  /// Shares what they wrote. Null where that's offered elsewhere, or can't
  /// be done now.
  final VoidCallback? onShare;

  /// Asks her node, and says [done], or why it didn't.
  Future<void> _ask(
    BuildContext context,
    Future<void> Function() ask,
    String done,
    VoidCallback? then,
  ) async {
    final messenger = ScaffoldMessenger.of(context);
    String said;
    try {
      await ask();
      then?.call();
      said = done;
    } catch (e) {
      said = describeError(e);
    }
    messenger.showSnackBar(SnackBar(content: Text(said)));
    onChanged?.call();
  }

  Future<void> _suggest(BuildContext context) async {
    final go = await confirm(
      context,
      title: hasProfile
          ? 'Suggest $name as a Writer?'
          : 'Suggest this Reader as a Writer?',
      says: suggestingWords(communityName),
      action: 'Suggest',
    );
    if (!go || !context.mounted) return;
    await _ask(
      context,
      () => node.app.communitySuggestWriter(id: community, identity: identity),
      suggestedNowWords,
      () => onDone?.call('suggest', identity),
    );
  }

  Future<void> _openProfile(BuildContext context) async {
    final blocked = await openProfile(
      context,
      node,
      identity: identity,
      name: name,
      community: community,
    );
    // Or she followed them there.
    (blocked ? onBlocked : onChanged)?.call();
  }

  @override
  Widget build(BuildContext context) {
    final online = node.reachability == Reachability.online;
    PopupMenuItem<String> item(String value, String words, {bool on = true}) =>
        PopupMenuItem(value: value, enabled: on, child: Text(words));
    return PopupMenuButton<String>(
      tooltip: 'More about $name',
      icon: const Icon(Icons.more_horiz, size: 20),
      onSelected: (choice) async {
        switch (choice) {
          case 'share':
            onShare?.call();
          case 'report':
            onReport();
          case 'profile':
            await _openProfile(context);
          case 'follow':
            await _ask(
              context,
              () => followSomebody(node, identity, community: community),
              followingWords(name),
              () => onDone?.call('follow', identity),
            );
          case 'suggest':
            await _suggest(context);
          case 'block':
            if (await blockPerson(
              context,
              node,
              identity: identity,
              name: name,
            )) {
              onBlocked?.call();
            }
        }
      },
      itemBuilder: (_) => [
        if (onShare != null) item('share', 'Share'),
        if (hasProfile) item('profile', 'Profile', on: online),
        if (canFollow) item('follow', 'Follow $name', on: online),
        if (canSuggest) item('suggest', 'Suggest as a Writer', on: online),
        item('block', 'Block $name', on: online),
        item('report', 'Report'),
      ],
    );
  }
}

/// Reactions under a post or a reply, the kind that came first first, and
/// what she can do there.
class ReactionRow extends StatelessWidget {
  const ReactionRow({
    super.key,
    required this.reactions,
    required this.others,
    required this.enabled,
    required this.mayTakeBack,
    required this.onReact,
    this.onAdd,
    this.onReply,
  });

  final List<CommunityReaction> reactions;

  /// Reactions of more kinds than are listed.
  final int others;

  /// She can write here now. What can't be done is greyed, and the field at
  /// the bottom says why.
  final bool enabled;

  /// She can take hers back now.
  final bool mayTakeBack;

  /// Adds hers of a kind, or takes back [own], hers that's among them.
  final void Function(String emoji, String? own) onReact;
  final VoidCallback? onAdd;
  final VoidCallback? onReply;

  @override
  Widget build(BuildContext context) {
    return Wrap(
      spacing: Space.xs,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        for (final r in reactions)
          _Chip(
            reaction: r,
            onTap: (r.own == null ? enabled && onAdd != null : mayTakeBack)
                ? () => onReact(r.emoji, r.own)
                : null,
          ),
        if (others > 0) Text('and $others more'),
        if (onAdd != null)
          IconButton(
            tooltip: 'React',
            visualDensity: VisualDensity.compact,
            onPressed: enabled ? onAdd : null,
            icon: const Icon(Icons.add_reaction_outlined, size: 20),
          ),
        if (onReply != null)
          TextButton(
            style: TextButton.styleFrom(visualDensity: VisualDensity.compact),
            onPressed: enabled ? onReply : null,
            child: const Text('Reply'),
          ),
      ],
    );
  }
}

/// One kind of reaction and how many: hers is marked. Tapping adds hers, or
/// takes it back.
class _Chip extends StatelessWidget {
  const _Chip({required this.reaction, required this.onTap});

  final CommunityReaction reaction;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final own = reaction.own != null;
    return Semantics(
      button: onTap != null,
      label:
          '${reaction.emoji}, ${reaction.count}'
          '${own ? ', yours among them' : ''}',
      hint: onTap == null
          ? null
          : own
          ? 'Takes yours back'
          : 'Adds yours',
      excludeSemantics: true,
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: Space.xs),
        child: Material(
          color: own ? scheme.primaryContainer : scheme.surfaceContainerHighest,
          shape: StadiumBorder(
            side: own ? BorderSide(color: scheme.primary) : BorderSide.none,
          ),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            onTap: onTap,
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: Space.s + 2,
                vertical: Space.xs + 2,
              ),
              child: Text('${reaction.emoji} ${reaction.count}'),
            ),
          ),
        ),
      ),
    );
  }
}
