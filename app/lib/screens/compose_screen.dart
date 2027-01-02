import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show listEquals, setEquals;
import 'package:flutter/material.dart';
import 'package:image_picker/image_picker.dart';
import 'package:video_player/video_player.dart';

import '../background_upload.dart';
import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../src/rust/api/osp.dart';
import '../widgets/sky_bar.dart';
import '../widgets/where_to_post.dart';

/// Most photos or videos in one post (the node's limit).
const _maxAttachments = 4;

/// Most communities one post can go to at once (the node's limit).
const _maxCommunities = 20;

/// Ask before uploading more than this on mobile data.
const _mobileDataWarnBytes = 20 << 20;

/// A post was discarded, and her node didn't say that it heard.
const discardedUnheardWords =
    "Discarded on this phone. Your node didn't answer: if it has all of the "
    "post already, it publishes it, and you can delete it then.";

/// Before she discards one that her node may have.
String discardWords({required bool heard}) => heard
    ? "It hasn't been published. What was sent so far is deleted."
    : "Your node hasn't answered, so it may have the post already. If it has "
          'all of it, it publishes it.';

/// Opens the phone's picker for up to `room` photos or videos.
typedef PickMedia = Future<List<XFile>> Function(int room);

/// How long a video on the phone is, or null if it can't be read.
typedef VideoLength = Future<Duration?> Function(String path);

Future<List<XFile>> _pickMedia(int room) => ImagePicker().pickMultipleMedia(
  limit: room > 1 ? room : null,
  requestFullMetadata: false,
);

/// Reads the length the way the phone's player would, without playing it.
/// One it can't read is left for the node to judge.
Future<Duration?> _videoLength(String path) async {
  final player = VideoPlayerController.file(File(path));
  try {
    await player.initialize().timeout(const Duration(seconds: 10));
    final length = player.value.duration;
    return length > Duration.zero ? length : null;
  } catch (e) {
    debugPrint("Couldn't read the length of a picked video: $e");
    return null;
  } finally {
    await player.dispose();
  }
}

/// Writes a post. Photos and videos go to the home node as they are; the
/// node makes smaller copies (photos up to 2048 pixels, videos 720p) and
/// strips their metadata before publishing.
///
/// With [unsent], it carries on sending a post that didn't finish instead.
/// With [community], the post goes there too, which she has agreed to
/// (`pickThis`).
class ComposeScreen extends StatefulWidget {
  const ComposeScreen({
    super.key,
    required this.node,
    this.unsent,
    this.community,
    this.pickMedia = _pickMedia,
    this.videoLength = _videoLength,
  });

  final HomeNode node;
  final UnsentPost? unsent;
  final CommunityDestination? community;
  final PickMedia pickMedia;
  final VideoLength videoLength;

  @override
  State<ComposeScreen> createState() => _ComposeScreenState();
}

class _Picked {
  _Picked(this.file, this.size);

  final XFile file;
  final int size;

  bool get isVideo {
    final type = file.mimeType;
    if (type != null) return type.startsWith('video/');
    final name = file.name.toLowerCase();
    return ['.mp4', '.mov', '.mkv', '.webm', '.3gp'].any(name.endsWith);
  }

  /// The name to show. On iOS the picker hands over a copy named
  /// `image_picker_<UUID>…`, which means nothing to the owner.
  bool get _named => !file.name.startsWith('image_picker_');

  String get label => _named ? file.name : (isVideo ? 'Video' : 'Photo');

  /// [label] at the start of a sentence about a video.
  String get videoSubject => _named ? file.name : 'A video';
}

class _ComposeScreenState extends State<ComposeScreen> {
  final _text = TextEditingController();
  final _files = <_Picked>[];
  final _background = BackgroundUpload();
  StreamSubscription<PostProgress>? _sending;
  PostProgress? _progress;

  /// Lost contact with the home node; trying again.
  bool _waiting = false;
  bool _discarding = false;

  /// The picker is handing over what was picked: on Android it first
  /// copies each file, which takes a while for a long video.
  bool _picking = false;

  /// The owner left while the node prepared the post: Home follows it now.
  bool _left = false;
  String? _error;
  final _errorKey = GlobalKey();

  /// Picked videos left out for being too long, and why.
  final _leftOut = <String>[];

  /// The post is kept on the phone after failing: try again or discard.
  bool _kept = false;

  /// The node said why it didn't take it: she can change it and post that.
  bool _refused = false;

  /// The node didn't answer when it was tried last.
  bool _unheard = false;

  /// The communities it goes to as well: their names by their codes.
  final _communities = <String, String>{};

  /// She subscribes to a community, and her node can post there.
  bool _canPlace = false;
  bool _online = true;

  int get _totalBytes => _files.fold(0, (sum, f) => sum + f.size);
  bool get _busy => _sending != null || _discarding;

  /// The text, files and communities can't change once the post is on its
  /// way, unless the node refused it.
  bool get _frozen => _busy || _kept && !_refused;

  @override
  void initState() {
    super.initState();
    widget.node.addListener(_nodeChanged);
    if (widget.community case final to?) _communities[to.id] = to.name;
    final unsent = widget.unsent;
    for (final id in unsent?.communities ?? const <String>[]) {
      _communities[id] = 'A community';
    }
    if (widget.node.frontPage) _askWhere();
    if (unsent != null) {
      _text.text = unsent.text;
      for (final f in unsent.files) {
        _files.add(_Picked(XFile(f.path), f.size));
      }
      _kept = true;
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => _send(widget.node.app.continuePost()),
      );
    }
  }

  @override
  void dispose() {
    widget.node.removeListener(_nodeChanged);
    _text.dispose();
    super.dispose();
  }

  /// A phone that goes offline while sending shows as waiting at once,
  /// rather than once the upload has had no answer for 30 seconds. It goes
  /// back to sending when the upload moves again.
  void _nodeChanged() {
    if (!mounted) return;
    final online = widget.node.reachability == Reachability.online;
    if (online && !_online && !_canPlace && widget.node.frontPage) {
      _askWhere();
    }
    _online = online;
    if (_sending == null || _waiting) return;
    if (widget.node.phoneOffline) {
      setState(() => _waiting = true);
      _notify();
    }
  }

  /// Asks the node for the communities she could post in. One from before it
  /// could do that refuses, and there's nothing to choose.
  Future<void> _askWhere() async {
    final List<CommunityDestination> all;
    try {
      all = await widget.node.app.communityDestinations();
    } catch (e) {
      debugPrint("No communities to post in: $e");
      return;
    }
    if (!mounted) return;
    setState(() {
      _canPlace = all.isNotEmpty;
      for (final to in all) {
        if (_communities.containsKey(to.id)) _communities[to.id] = to.name;
      }
    });
  }

  Future<void> _addCommunity() async {
    final to = await pickCommunity(
      context,
      widget.node,
      not: _communities.keys.toSet(),
    );
    if (to != null && mounted) setState(() => _communities[to.id] = to.name);
  }

  Future<void> _pick() async {
    final room = _maxAttachments - _files.length;
    if (room <= 0 || _picking) return;
    setState(() {
      _picking = true;
      _leftOut.clear();
    });
    final added = <_Picked>[];
    final leftOut = <String>[];
    // The node's own limit; it checks too, after the upload.
    final limit = widget.node.status?.maxVideoSecs;
    try {
      final picked = await widget.pickMedia(room);
      for (final file in picked.take(room)) {
        final f = _Picked(file, await File(file.path).length());
        if (limit != null && f.isVideo) {
          final length = await widget.videoLength(file.path);
          if (length != null && length > Duration(seconds: limit)) {
            leftOut.add(
              '${f.videoSubject} is ${formatDuration(length.inMilliseconds)} long. '
              'Videos can be up to ${formatLimit(limit)}.',
            );
            continue;
          }
        }
        added.add(f);
      }
    } finally {
      if (mounted) setState(() => _picking = false);
    }
    if (!mounted) return;
    setState(() {
      _files.addAll(added);
      _leftOut.addAll(leftOut);
    });
  }

  /// Leaving while the node prepares the post: the node has all of it and
  /// finishes it without the phone, so the phone stops waiting here and
  /// Home shows how it's going. A failure shows there too, as the node
  /// keeps its reason.
  void _leave() {
    _left = true;
    _background.stop();
    widget.node.leftWhilePreparing();
  }

  Future<void> _post() async {
    if (_text.text.trim().isEmpty && _files.isEmpty) return;
    if (widget.node.onMobileData && _totalBytes > _mobileDataWarnBytes) {
      final go = await _ask(
        title: 'Upload on mobile data?',
        text:
            "You're on mobile data. Posting sends ${formatBytes(_totalBytes)} to your home "
            'node, which then makes a smaller version to publish.',
        no: 'Wait for Wi-Fi',
        yes: 'Upload',
      );
      if (go != true) return;
    }
    final pending = widget.node.app.pendingPost();
    if (_kept && pending != null) {
      // This one, which the node refused.
      if (_same(pending)) return _send(widget.node.app.continuePost());
      try {
        await widget.node.discardPost(keepFiles: true);
      } catch (e) {
        return _sayWhy(describeError(e));
      }
      if (!mounted) return;
    } else if (pending != null) {
      final go = await _ask(
        title: 'Discard the unsent post?',
        text:
            "A post that didn't finish sending is waiting. Posting this one "
            'discards it.',
        no: 'Keep it',
        yes: 'Discard it',
      );
      if (go != true) return;
      try {
        await widget.node.discardPost();
      } catch (_) {
        // Too late to stop it: the node publishes it.
      }
    }

    // Out of the picker's folder, which the phone may clear, so the post
    // can carry on later.
    final List<String> files;
    try {
      files = await widget.node.uploads.take([
        for (final f in _files) f.file.path,
      ]);
    } catch (e) {
      return _sayWhy(describeError(e));
    }
    if (!mounted) return;
    setState(() {
      for (final (i, f) in _files.toList().indexed) {
        _files[i] = _Picked(
          XFile(files[i], name: f.file.name, mimeType: f.file.mimeType),
          f.size,
        );
      }
    });
    final (app, text) = (widget.node.app, _text.text.trim());
    _send(
      _communities.isEmpty
          ? app.post(text: text, files: files)
          : app.postInCommunities(
              text: text,
              files: files,
              communities: [..._communities.keys],
            ),
    );
  }

  /// Whether what's on the screen is what was sent before.
  bool _same(UnsentPost kept) =>
      kept.text == _text.text.trim() &&
      listEquals(
        [for (final f in kept.files) f.path],
        [for (final f in _files) f.file.path],
      ) &&
      setEquals({...?kept.communities}, _communities.keys.toSet());

  void _send(Stream<PostProgress> stream) {
    setState(() {
      _kept = false;
      _refused = false;
      _unheard = false;
      _error = null;
      _progress = null;
      _waiting = false;
    });
    widget.node.uploading = true;
    _background.start();
    _sending = stream.listen(
      (p) {
        if (_left) {
          _afterLeaving(p);
          return;
        }
        switch (p.stage) {
          case PostStage.done:
            _finish(null, post: p.message);
          case PostStage.failed:
            _finish(_failure(p), kept: p.kept, unheard: p.noContact);
          case PostStage.waiting:
            setState(() => _waiting = true);
            _notify();
          default:
            setState(() {
              _progress = p;
              _waiting = false;
            });
            _notify();
        }
      },
      onError: (Object e) => _left
          ? widget.node.leftWhilePreparing()
          : _finish(
              describeError(e),
              kept: widget.node.app.pendingPost() != null,
            ),
    );
  }

  /// The end of a post the owner left while it was being prepared.
  void _afterLeaving(PostProgress p) {
    switch (p.stage) {
      case PostStage.done:
        _sending?.cancel();
        widget.node.publishedAfterLeaving([
          for (final f in _files) f.file.path,
        ]);
      case PostStage.failed:
        // Lost contact, say: the node may still finish it, and says so.
        _sending?.cancel();
        widget.node.leftWhilePreparing();
      default:
    }
  }

  String _failure(PostProgress p) {
    if (!p.noContact) return p.message ?? 'unknown error';
    if (widget.node.phoneOffline) return 'your phone is offline.';
    return "your home computer isn't answering: is it on and online?";
  }

  /// Shows the post's progress in the notification.
  void _notify() {
    final p = _progress;
    final percent = p == null || p.total == 0 ? null : p.sent * 100 ~/ p.total;
    if (p?.stage == PostStage.processing) {
      _background.show('Your node is preparing your post', '');
    } else if (_waiting) {
      // Not null: nothing is happening, rather than nothing to measure.
      _background.show(
        'Sending your post',
        'Waiting for your node…',
        percent: percent ?? 0,
      );
    } else if (p != null) {
      _background.show(
        'Sending your post',
        '$percent% of ${formatBytes(p.total)}',
        percent: percent,
      );
    }
  }

  /// Says that it's out, and in which communities it isn't yet.
  Future<void> _sayPosted(String? post) async {
    final messenger = ScaffoldMessenger.of(context);
    var words = 'Posted.';
    if (post != null && _communities.isNotEmpty) {
      try {
        final places = await widget.node.app.postPlaces(post: post);
        final left = [
          for (final MapEntry(key: id, value: name) in _communities.entries)
            if (!places.any((p) => p.id == id)) name,
        ];
        words = [
          words,
          for (final p in places)
            if (p.state == PostInState.waiting) placeWords(p),
          if (left.isNotEmpty) leftOutWords(left),
        ].join(' ');
      } catch (e) {
        debugPrint("Couldn't ask where a new post stands: $e");
      }
    }
    messenger.showSnackBar(SnackBar(content: Text(words)));
  }

  /// [post] is the new post's ID, once it's out.
  void _finish(
    String? error, {
    bool kept = false,
    bool unheard = false,
    String? post,
  }) {
    widget.node.uploading = false;
    _background.stop(sent: error == null);
    _sending?.cancel();
    _sending = null;
    if (error == null) {
      widget.node.uploads.release([for (final f in _files) f.file.path]);
      widget.node.checkUnsent();
      if (!mounted) return;
      _sayPosted(post);
      widget.node.refresh();
      _close(posted: true);
      return;
    }
    widget.node.checkUnsent();
    if (!mounted) return;
    setState(() {
      _error = error;
      _kept = kept;
      _unheard = unheard;
      _refused = kept && !unheard;
    });
    _bringErrorIntoView();
    if (_refused) _sayWhichLeft(error);
  }

  /// Why it isn't on its way, before anything was sent.
  void _sayWhy(String error) {
    if (!mounted) return;
    setState(() => _error = error);
    _bringErrorIntoView();
  }

  /// What went wrong stands under everything else, where the keyboard would
  /// hide it: she'd tap *Post*, and nothing would seem to happen.
  void _bringErrorIntoView() {
    FocusManager.instance.primaryFocus?.unfocus();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final error = _errorKey.currentContext;
      if (error == null) return;
      Scrollable.ensureVisible(
        error,
        // With room under it for what she can do.
        alignment: 0.6,
        duration: const Duration(milliseconds: 200),
      );
    });
  }

  /// A post goes to all its communities or isn't taken. If that's because
  /// she left one meanwhile, it says which, for her to take off.
  Future<void> _sayWhichLeft(String error) async {
    if (_communities.isEmpty) return;
    try {
      final all = await widget.node.app.communityDestinations();
      final left = [
        for (final MapEntry(key: id, value: name) in _communities.entries)
          if (!all.any((d) => d.id == id)) name,
      ];
      if (left.isEmpty || !mounted || _error != error) return;
      setState(() => _error = leftWhileWritingWords(left));
    } catch (e) {
      // What her node said stays.
      debugPrint("Couldn't ask which communities are left: $e");
    }
  }

  /// Stops the post and discards it, on the phone and the node.
  Future<void> _discard() async {
    final go = await _ask(
      title: 'Discard this post?',
      text: discardWords(heard: !_waiting && !_unheard),
      no: 'Keep it',
      yes: 'Discard',
    );
    if (go != true || !mounted) return;
    setState(() => _discarding = true);
    _sending?.cancel();
    _sending = null;
    widget.node.uploading = false;
    _background.stop();
    String message;
    try {
      message = await widget.node.discardPost()
          ? 'Post discarded.'
          : discardedUnheardWords;
    } catch (e) {
      message = 'Too late to discard: ${describeError(e)}';
    }
    if (!mounted) return;
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text(message)));
    _close();
  }

  /// Closes this screen, and a dialog open on it, such as "Discard this
  /// post?" when the post finishes first. Whoever opened it hears whether
  /// the post is out.
  void _close({bool posted = false}) {
    final route = ModalRoute.of(context);
    Navigator.of(context)
      ..popUntil((r) => r == route)
      ..pop(posted);
  }

  Future<bool?> _ask({
    required String title,
    required String text,
    required String no,
    required String yes,
  }) {
    return showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: Text(text),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(no),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(yes),
          ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final canPost =
        !_frozen && (_text.text.trim().isNotEmpty || _files.isNotEmpty);
    final preparing = _progress?.stage == PostStage.processing;
    return PopScope(
      canPop: !_busy || (preparing && !_discarding),
      onPopInvokedWithResult: (didPop, _) {
        // Not after the post finished: that closes the screen too.
        if (didPop && preparing && _sending != null) {
          _leave();
        } else if (!didPop) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(
              content: Text('Please wait until your post is sent.'),
            ),
          );
        }
      },
      child: Scaffold(
        appBar: SkyBar(
          AppBar(
            title: Text(widget.unsent == null ? 'New post' : 'Unsent post'),
            actions: [
              Padding(
                padding: const EdgeInsets.only(right: 12),
                child: FilledButton(
                  onPressed: canPost ? _post : null,
                  child: const Text('Post'),
                ),
              ),
            ],
          ),
        ),
        body: ListView(
          padding: const EdgeInsets.all(16),
          children: [
            TextField(
              controller: _text,
              enabled: !_frozen,
              autofocus: widget.unsent == null,
              minLines: 4,
              maxLines: 12,
              onChanged: (_) => setState(() {}),
              decoration: const InputDecoration(
                hintText: "What's new?",
                border: OutlineInputBorder(),
              ),
            ),
            const SizedBox(height: 12),
            // One that goes to communities says so, whatever is switched off.
            if (_canPlace && widget.node.frontPage ||
                _communities.isNotEmpty) ...[
              WhereRow(
                communities: _communities,
                onAdd: _frozen || _communities.length >= _maxCommunities
                    ? null
                    : _addCommunity,
                onRemove: _frozen
                    ? null
                    : (id) => setState(() => _communities.remove(id)),
              ),
              const SizedBox(height: 12),
            ],
            for (final f in _files)
              ListTile(
                contentPadding: EdgeInsets.zero,
                leading: f.isVideo
                    ? const Icon(Icons.movie_outlined, size: 40)
                    : ClipRRect(
                        borderRadius: BorderRadius.circular(4),
                        child: Image.file(
                          File(f.file.path),
                          width: 48,
                          height: 48,
                          fit: BoxFit.cover,
                          errorBuilder: (_, _, _) =>
                              const Icon(Icons.broken_image_outlined, size: 40),
                        ),
                      ),
                title: Text(f.label, overflow: TextOverflow.ellipsis),
                subtitle: Text(formatBytes(f.size)),
                trailing: IconButton(
                  icon: const Icon(Icons.close),
                  onPressed: _frozen
                      ? null
                      : () => setState(() => _files.remove(f)),
                ),
              ),
            for (final why in _leftOut)
              Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: Text(
                  'Not added: $why',
                  style: TextStyle(color: theme.colorScheme.error),
                ),
              ),
            if (_picking)
              const _Working(text: 'Adding what you picked…')
            else if (_files.length < _maxAttachments && !_frozen)
              OutlinedButton.icon(
                onPressed: _pick,
                icon: const Icon(Icons.add_photo_alternate_outlined),
                label: const Text('Add photos or videos'),
              ),
            if (_files.isNotEmpty) ...[
              const SizedBox(height: 8),
              Text(
                'Your node makes smaller copies (photos up to 2048 pixels, videos '
                '720p) and removes location and camera details before publishing. '
                'Videos can be up to ${formatLimit(widget.node.status?.maxVideoSecs ?? 600)}.',
                style: theme.textTheme.bodySmall,
              ),
              if (widget.node.onMobileData)
                Text(
                  "You're on mobile data: posting uploads ${formatBytes(_totalBytes)}.",
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
            ],
            const SizedBox(height: 16),
            if (_discarding)
              const _Working(text: 'Discarding…')
            else if (_sending != null) ...[
              _ProgressView(progress: _progress, waiting: _waiting),
              if (preparing) ...[
                const SizedBox(height: 8),
                Text(
                  'You can leave this screen: your node finishes the post '
                  'without your phone, and Home shows when it’s published.',
                  style: theme.textTheme.bodySmall,
                ),
              ] else
                Align(
                  alignment: Alignment.centerRight,
                  child: TextButton(
                    onPressed: _discard,
                    child: const Text('Cancel'),
                  ),
                ),
            ],
            if (_error != null)
              Text(
                key: _errorKey,
                "Couldn't post: $_error",
                style: TextStyle(color: theme.colorScheme.error),
              ),
            if (_kept && !_busy) ...[
              const SizedBox(height: 8),
              Text(
                _refused
                    ? 'You can change it and post it again. Until then it is '
                          'kept on this phone as it was.'
                    : 'The post is kept on this phone, to try again later.',
                style: theme.textTheme.bodySmall,
              ),
              const SizedBox(height: 8),
              Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: [
                  TextButton(onPressed: _discard, child: const Text('Discard')),
                  if (!_refused) ...[
                    const SizedBox(width: 8),
                    FilledButton(
                      onPressed: () => _send(widget.node.app.continuePost()),
                      child: const Text('Try again'),
                    ),
                  ],
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _ProgressView extends StatelessWidget {
  const _ProgressView({required this.progress, required this.waiting});

  final PostProgress? progress;
  final bool waiting;

  @override
  Widget build(BuildContext context) {
    final p = progress;
    if (p != null && p.stage == PostStage.processing) {
      return const _Working(text: 'Your node is preparing your post…');
    }
    if (p == null || p.total == 0) {
      return _Working(
        text: waiting ? 'Waiting for your node…' : 'Connecting to your node…',
      );
    }
    final fraction = p.sent / p.total;
    final sent =
        '${(fraction * 100).round()}% (${formatBytes(p.sent)} of ${formatBytes(p.total)})';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        LinearProgressIndicator(value: fraction),
        const SizedBox(height: 8),
        Text(
          waiting
              ? 'Waiting for your node… $sent sent so far'
              : 'Sending to your node: $sent',
        ),
      ],
    );
  }
}

class _Working extends StatelessWidget {
  const _Working({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const LinearProgressIndicator(),
        const SizedBox(height: 8),
        Text(text),
      ],
    );
  }
}
