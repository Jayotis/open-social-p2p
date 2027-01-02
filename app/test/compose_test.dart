import 'dart:async';
import 'dart:io';

import 'package:connectivity_plus/connectivity_plus.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:image_picker/image_picker.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/compose_screen.dart';
import 'package:osp_app/shell.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';

/// The Rust side, as far as posting goes. Each post or continue gets a
/// stream the test feeds.
class FakeApp implements OspApp {
  UnsentPost? pending;
  final sends = <StreamController<PostProgress>>[];
  var discards = 0;
  Object? discardError;

  StreamController<PostProgress> get sending => sends.last;

  @override
  UnsentPost? pendingPost() => pending;

  @override
  Stream<PostProgress> continuePost() {
    sends.add(StreamController());
    return sending.stream;
  }

  @override
  Stream<PostProgress> post({
    required String text,
    required List<String> files,
  }) => continuePost();

  /// Whether the node answers when a post is discarded.
  bool hears = true;

  @override
  Future<bool> discardPost() async {
    discards++;
    pending = null;
    if (discardError case final e?) throw e;
    return hears;
  }

  /// What the node says of the unsent post.
  UnsentStatus? nodeSays;

  @override
  Future<UnsentStatus?> unsentStatus() async {
    if (nodeSays?.stage == UnsentStage.posted) pending = null;
    return nodeSays;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

PostProgress progress(
  PostStage stage, {
  int sent = 0,
  int total = 0,
  String? message,
  bool kept = false,
  bool noContact = false,
}) => PostProgress(
  stage: stage,
  sent: sent,
  total: total,
  message: message,
  kept: kept,
  noContact: noContact,
);

void main() {
  late Directory root;
  late FakeApp app;
  late HomeNode node;
  late UnsentPost unsent;

  /// What the screen asked of the phone's background upload.
  late List<MethodCall> background;

  setUp(() {
    background = [];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('osp/background_upload'),
          (call) async {
            background.add(call);
            return null;
          },
        );
    root = Directory.systemTemp.createTempSync('compose_test');
    final uploads = UploadsFolder(
      Directory('${root.path}/uploads'),
      pickerDir: Directory('${root.path}/cache'),
    );
    final clip = File('${root.path}/uploads/post1/0/clip.mp4')
      ..createSync(recursive: true)
      ..writeAsBytesSync(List.filled(1000, 0));
    unsent = UnsentPost(
      text: 'Our furnace',
      files: [UnsentFile(path: clip.path, size: 1000)],
      started: DateTime.now().toUtc().toIso8601String(),
    );
    app = FakeApp()..pending = unsent;
    node = HomeNode.forTests(app, uploads);
  });
  tearDown(() => root.deleteSync(recursive: true));

  /// Opens the compose screen from a screen below it, carrying on with the
  /// unsent post.
  Future<void> openUnsent(WidgetTester tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => Navigator.of(context).push(
                MaterialPageRoute(
                  builder: (_) => ComposeScreen(node: node, unsent: unsent),
                ),
              ),
              child: const Text('below'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('below'));
    await settle(tester);
  }

  testWidgets('an unsent post carries on, waits, and is posted', (
    tester,
  ) async {
    await openUnsent(tester);
    expect(app.sends, hasLength(1), reason: 'carried on at once');
    expect(find.text('Our furnace'), findsOneWidget);

    app.sending.add(progress(PostStage.sending, sent: 500, total: 1000));
    await settle(tester);
    expect(find.textContaining('Sending to your node: 50%'), findsOne);
    expect(find.text('Cancel'), findsOneWidget);

    app.sending.add(progress(PostStage.waiting));
    await settle(tester);
    expect(find.textContaining('Waiting for your node… 50%'), findsOne);

    // The phone going offline shows at once, before the upload gives up.
    app.sending.add(progress(PostStage.sending, sent: 600, total: 1000));
    await settle(tester);
    expect(find.textContaining('Sending to your node: 60%'), findsOne);
    node.networkChangedForTests([ConnectivityResult.none]);
    await settle(tester);
    expect(find.textContaining('Waiting for your node… 60%'), findsOne);
    node.networkChangedForTests([ConnectivityResult.wifi]);
    app.sending.add(progress(PostStage.sending, sent: 700, total: 1000));
    await settle(tester);
    expect(find.textContaining('Sending to your node: 70%'), findsOne);

    // An always-on VPN left with no network under it is offline too.
    node.networkChangedForTests([ConnectivityResult.vpn]);
    await settle(tester);
    expect(find.textContaining('Waiting for your node… 70%'), findsOne);
    node.networkChangedForTests([
      ConnectivityResult.wifi,
      ConnectivityResult.vpn,
    ]);
    app.sending.add(progress(PostStage.sending, sent: 800, total: 1000));
    await settle(tester);
    expect(find.textContaining('Sending to your node: 80%'), findsOne);

    app.sending.add(progress(PostStage.processing, sent: 1000, total: 1000));
    await settle(tester);
    expect(find.textContaining('is preparing your post'), findsOneWidget);
    expect(find.text('Cancel'), findsNothing, reason: 'too late to cancel');

    app.pending = null;
    app.sending.add(progress(PostStage.done, message: 'post-id'));
    await settle(tester, until: shown(find.text('Posted.')));
    expect(find.text('Posted.'), findsOneWidget);
    expect(find.byType(ComposeScreen), findsNothing);
    expect(
      Directory('${root.path}/uploads/post1').existsSync(),
      isFalse,
      reason: "the post's files are deleted",
    );
    expect(background.first.method, 'start');
    expect(background.last.method, 'stop');
    expect(background.last.arguments, {'sent': true});
  });

  testWidgets('a post that gave up says why, is kept, and can try again', (
    tester,
  ) async {
    await openUnsent(tester);
    app.sending.add(
      progress(
        PostStage.failed,
        message: 'no contact',
        kept: true,
        noContact: true,
      ),
    );
    await settle(tester);
    expect(
      find.text(
        "Couldn't post: your home computer isn't answering: is it on and online?",
      ),
      findsOneWidget,
    );
    expect(find.textContaining('kept on this phone'), findsOneWidget);
    expect(background.last.method, 'stop');
    expect(background.last.arguments, {'sent': false});

    await tester.tap(find.text('Try again'));
    await settle(tester);
    expect(app.sends, hasLength(2));
    expect(background.last.method, 'start');
    expect(find.text('Try again'), findsNothing);
    expect(find.text('Cancel'), findsOneWidget);
  });

  testWidgets('Cancel discards the post after asking', (tester) async {
    await openUnsent(tester);
    app.sending.add(progress(PostStage.sending, sent: 100, total: 1000));
    await settle(tester);

    await tester.tap(find.text('Cancel'));
    await settle(tester);
    await tester.tap(find.text('Keep it'));
    await settle(tester);
    expect(app.discards, 0);

    await tester.tap(find.text('Cancel'));
    await settle(tester);
    await tester.tap(find.text('Discard'));
    await settle(tester, until: shown(find.text('Post discarded.')));
    expect(app.discards, 1);
    expect(find.text('Post discarded.'), findsOneWidget);
    expect(background.last.method, 'stop');
    expect(background.last.arguments, {'sent': false});
    expect(find.byType(ComposeScreen), findsNothing);
  });

  testWidgets('one the node never answered for is not said to be unpublished', (
    tester,
  ) async {
    app.hears = false;
    await openUnsent(tester);
    app.sending.add(progress(PostStage.waiting));
    await settle(tester);
    await tester.tap(find.text('Cancel'));
    await settle(tester);
    expect(find.text(discardWords(heard: false)), findsOneWidget);
    await tester.tap(find.text('Discard'));
    await settle(tester, until: shown(find.text(discardedUnheardWords)));
    expect(find.text(discardedUnheardWords), findsOneWidget);
    expect(find.text('Post discarded.'), findsNothing);
  });

  testWidgets('a post finishing while "Discard?" is open closes both', (
    tester,
  ) async {
    await openUnsent(tester);
    app.sending.add(progress(PostStage.sending, sent: 100, total: 1000));
    await settle(tester);
    await tester.tap(find.text('Cancel'));
    await settle(tester);
    expect(find.text('Discard this post?'), findsOneWidget);

    app.sending.add(progress(PostStage.done, message: 'post-id'));
    await settle(tester);
    expect(find.text('Discard this post?'), findsNothing);
    expect(find.byType(ComposeScreen), findsNothing);
    expect(find.text('below'), findsOneWidget);
    expect(app.discards, 0);
  });

  testWidgets('too late to discard says so', (tester) async {
    await openUnsent(tester);
    app.sending.add(progress(PostStage.failed, message: 'busy', kept: true));
    await settle(tester);
    app.discardError = Exception(
      'your home node is already preparing this post',
    );

    await tester.tap(find.text('Discard'));
    await settle(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Discard'));
    final late = find.textContaining('Too late to discard');
    await settle(tester, until: shown(late));
    expect(late, findsOneWidget);
    expect(find.byType(ComposeScreen), findsNothing);
  });

  testWidgets('leaving while the node prepares the post hands it to Home', (
    tester,
  ) async {
    await openUnsent(tester);
    app.sending.add(progress(PostStage.sending, sent: 500, total: 1000));
    await settle(tester);
    // Not while the phone still has some of it to send.
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.byType(ComposeScreen), findsOneWidget);
    expect(find.text('Please wait until your post is sent.'), findsOneWidget);

    app.sending.add(progress(PostStage.processing, sent: 1000, total: 1000));
    await settle(tester);
    expect(find.textContaining('You can leave this screen'), findsOneWidget);

    app.nodeSays = UnsentStatus(
      stage: UnsentStage.preparing,
      received: 0,
      total: 0,
    );
    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.byType(ComposeScreen), findsNothing);
    expect(node.uploading, isFalse);
    expect(node.unsent, same(unsent));
    expect(node.unsentStatus?.stage, UnsentStage.preparing);
    expect(background.last.method, 'stop');

    app.pending = null;
    app.sending.add(progress(PostStage.done, message: 'post-id'));
    await settle(tester, until: () => node.unsentPublished);
    expect(node.unsent, isNull);
    expect(node.unsentPublished, isTrue);
    expect(find.text('Posted.'), findsNothing);
    expect(find.text('below'), findsOneWidget);
    expect(File(unsent.files.single.path).existsSync(), isFalse);
  });

  testWidgets('a video longer than the node takes is left out when picked', (
    tester,
  ) async {
    node.status = nodeStatus(maxVideoSecs: 600);
    final picked = <XFile>[];
    for (final name in ['long.mp4', 'short.mp4', 'photo.jpg']) {
      final file = File('${root.path}/cache/$name')
        ..createSync(recursive: true)
        ..writeAsBytesSync(List.filled(10, 0));
      picked.add(XFile(file.path));
    }
    const lengths = {
      'long.mp4': Duration(minutes: 11),
      'short.mp4': Duration(minutes: 9, seconds: 50),
    };
    final asked = <String>[];
    await tester.pumpWidget(
      MaterialApp(
        home: ComposeScreen(
          node: node,
          pickMedia: (_) async => picked,
          videoLength: (path) async {
            final name = path.split('/').last;
            asked.add(name);
            return lengths[name];
          },
        ),
      ),
    );
    await tester.tap(find.text('Add photos or videos'));
    await waitForPicked(tester);
    expect(
      find.text(
        'Not added: long.mp4 is 11:00 long. Videos can be up to 10 minutes.',
      ),
      findsOneWidget,
    );
    expect(find.text('long.mp4'), findsNothing);
    expect(find.text('short.mp4'), findsOneWidget);
    expect(find.text('photo.jpg'), findsOneWidget);
    expect(asked, ['long.mp4', 'short.mp4'], reason: 'only videos are read');
  });

  testWidgets('iOS picker copies show as Video or Photo, not their names', (
    tester,
  ) async {
    node.status = nodeStatus(maxVideoSecs: 600);
    const long =
        'image_picker_F60F7619-2412-410D-AE17-E80A55A37417-1IMG_0112.mov';
    const short =
        'image_picker_0A1B2C3D-0000-1111-2222-333344445555-1IMG_0113.mov';
    const photo =
        'image_picker_99887766-5544-3322-1100-AABBCCDDEEFF-1IMG_0114.jpg';
    final picked = <XFile>[];
    for (final name in [long, short, photo]) {
      final file = File('${root.path}/cache/$name')
        ..createSync(recursive: true)
        ..writeAsBytesSync(List.filled(10, 0));
      picked.add(XFile(file.path));
    }
    await tester.pumpWidget(
      MaterialApp(
        home: ComposeScreen(
          node: node,
          pickMedia: (_) async => picked,
          videoLength: (path) async => path.endsWith(long)
              ? const Duration(seconds: 627)
              : const Duration(seconds: 5),
        ),
      ),
    );
    await tester.tap(find.text('Add photos or videos'));
    await waitForPicked(tester);
    expect(
      find.text(
        'Not added: A video is 10:27 long. Videos can be up to 10 minutes.',
      ),
      findsOneWidget,
    );
    expect(find.text('Video'), findsOneWidget);
    expect(find.text('Photo'), findsOneWidget);
    expect(find.textContaining('image_picker_'), findsNothing);
  });

  testWidgets('a node that doesn\'t give its limit leaves the check to it', (
    tester,
  ) async {
    node.status = nodeStatus(maxVideoSecs: null);
    final file = File('${root.path}/cache/long.mp4')
      ..createSync(recursive: true)
      ..writeAsBytesSync(List.filled(10, 0));
    await tester.pumpWidget(
      MaterialApp(
        home: ComposeScreen(
          node: node,
          pickMedia: (_) async => [XFile(file.path)],
          videoLength: (_) async => const Duration(hours: 1),
        ),
      ),
    );
    await tester.tap(find.text('Add photos or videos'));
    await waitForPicked(tester);
    expect(find.text('long.mp4'), findsOneWidget);
    expect(find.textContaining('Not added'), findsNothing);
  });

  testWidgets('Home offers to carry on with an unsent post', (tester) async {
    node.unsent = unsent;
    await tester.pumpWidget(MaterialApp(home: AppShell(node: node)));
    await settle(tester);
    expect(find.text("A post didn't finish sending"), findsOneWidget);
    expect(find.textContaining('"Our furnace"'), findsOneWidget);

    // Not while it's being sent.
    node.uploading = true;
    await tester.pumpWidget(MaterialApp(home: AppShell(node: node)));
    expect(find.text("A post didn't finish sending"), findsNothing);
    node.uploading = false;
    await tester.pumpWidget(MaterialApp(home: AppShell(node: node)));

    await tester.tap(find.text('Continue'));
    await settle(tester);
    expect(find.byType(ComposeScreen), findsOneWidget);
    expect(app.sends, hasLength(1));
  });

  testWidgets('Home says the node is still finishing a post, then that it '
      'published it', (tester) async {
    node.unsent = unsent;
    app.nodeSays = UnsentStatus(
      stage: UnsentStage.preparing,
      received: 0,
      total: 0,
    );
    await node.askAboutUnsent();
    await tester.pumpWidget(MaterialApp(home: AppShell(node: node)));
    await settle(tester);
    expect(find.text('Still finishing on your node'), findsOneWidget);
    // Nothing to send, and too late to discard.
    expect(find.text('Continue'), findsNothing);
    expect(find.text('Discard'), findsNothing);

    app.nodeSays = UnsentStatus(
      stage: UnsentStage.posted,
      received: 0,
      total: 0,
      message: 'post-id',
    );
    await tester.runAsync(node.askAboutUnsent);
    await tester.pumpWidget(MaterialApp(home: AppShell(node: node)));
    await settle(tester);
    expect(find.text('Still finishing on your node'), findsNothing);
    expect(node.unsent, isNull);
    expect(find.textContaining('published it'), findsOneWidget);
    expect(File(unsent.files.single.path).existsSync(), isFalse);

    await tester.tap(find.text('OK'));
    expect(node.unsentPublished, isFalse);
    // The app's ListenableBuilder sits above the shell.
    await tester.pumpWidget(MaterialApp(home: AppShell(node: node)));
    await settle(tester);
    expect(find.textContaining('published it'), findsNothing);
  });

  testWidgets("a post the node couldn't publish says why, and can only be "
      'discarded', (tester) async {
    node.unsent = unsent;
    app.nodeSays = UnsentStatus(
      stage: UnsentStage.failed,
      received: 0,
      total: 0,
      message: 'the video could not be read',
    );
    await node.askAboutUnsent();
    await tester.pumpWidget(MaterialApp(home: AppShell(node: node)));
    await settle(tester);
    expect(find.text("Your node couldn't publish a post"), findsOneWidget);
    expect(find.text('the video could not be read'), findsOneWidget);
    expect(find.text('Continue'), findsNothing);
    expect(find.text('Discard'), findsOneWidget);
  });

  testWidgets('a node that can\'t say leaves the card as it was', (
    tester,
  ) async {
    node.unsent = unsent;
    final old = _OldNodeApp()..pending = unsent;
    final oldNode = HomeNode.forTests(old, node.uploads)..unsent = unsent;
    await oldNode.askAboutUnsent();
    expect(oldNode.unsent, same(unsent));
    expect(oldNode.unsentStatus, isNull);
  });
}

NodeStatus nodeStatus({required int? maxVideoSecs}) => NodeStatus(
  name: 'Alice',
  version: '0.1.0',
  uptimeSecs: 3600,
  follows: 0,
  followers: 0,
  devices: 1,
  relayConnected: true,
  problems: const [],
  path: 'direct',
  trustRequests: 0,
  replyRequests: 0,
  activityUnread: 0,
  communityActivityUnread: 0,
  overTor: false,
  torStarting: false,
  hostedPosts: 0,
  servedLatelyBytes: 0,
  spaceBytes: 0,
  lookedForPeople: true,
  maxVideoSecs: maxVideoSecs,
);

/// An app talking to a node from before `UploadStatus`.
class _OldNodeApp extends FakeApp {
  @override
  Future<UnsentStatus?> unsentStatus() async =>
      throw Exception('update your home node');
}

/// Waits until what was picked is added: reading the files takes real
/// time.
Future<void> waitForPicked(WidgetTester tester) async {
  for (var i = 0; i < 50; i++) {
    await tester.runAsync(() => Future.delayed(Duration(milliseconds: 20)));
    await tester.pump();
    if (find.text('Adding what you picked…').evaluate().isEmpty) return;
  }
  fail('still adding what was picked');
}

/// Whether [what] is on the screen, for `settle`.
bool Function() shown(Finder what) =>
    () => what.evaluate().isNotEmpty;

/// Lets screens and dialogs come and go. (Progress bars that never stop
/// moving rule out `pumpAndSettle`.) What needs files first takes real time,
/// and more of it on a busy machine: that's waited for [until] it's so.
Future<void> settle(WidgetTester tester, {bool Function()? until}) async {
  for (var i = 0; until != null && !until() && i < 250; i++) {
    await tester.runAsync(
      () => Future.delayed(const Duration(milliseconds: 20)),
    );
    await tester.pump();
  }
  for (var i = 0; i < 5; i++) {
    await tester.pump(const Duration(milliseconds: 200));
  }
}
