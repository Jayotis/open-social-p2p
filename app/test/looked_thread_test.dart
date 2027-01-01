import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/looked_thread.dart';
import 'package:osp_app/src/rust/api/osp.dart';

LookedAtReply lookedAt(
  String id, {
  String? under,
  String author = 'bob',
  String? text,
  int? ms,
  CommunityNotShown? gone,
  LookedAtStanding checked = LookedAtStanding.unchecked,
}) => LookedAtReply(
  id: id,
  parent: under,
  authorIdentity: author,
  publishedMs: ms ?? _ms++,
  text: gone == null ? text ?? 'reply $id' : null,
  notShown: gone,
  checked: checked,
);

int _ms = 1000;

bool oneEmoji(String text) => const {'👍', '🌱'}.contains(text);

LookedThread thread(List<LookedAtReply> replies) =>
    LookedThread(replies, oneEmoji: oneEmoji);

List<String> lines(LookedThread t, [String? about]) => [
  for (final r in t.rows(about)) '${'-' * r.depth}${r.reply.id}',
];

void main() {
  test('each reply stands under what it answers, the oldest first', () {
    final t = thread([
      lookedAt('c', ms: 30),
      lookedAt('a', ms: 10),
      lookedAt('a2', under: 'a', ms: 40),
      lookedAt('a1', under: 'a', ms: 20),
      lookedAt('a1x', under: 'a1', ms: 50),
      // The same moment: by ID.
      lookedAt('b', ms: 30),
    ]);
    expect(lines(t), ['a', '-a1', '--a1x', '-a2', 'b', 'c']);
    expect(lines(t, 'a'), ['a1', '-a1x', 'a2']);
    expect([for (final r in t.above('a1x')) r.id], ['a', 'a1']);
    expect(t.above('a'), isEmpty);
    expect(t.find('a1x')!.parent, 'a1');
  });

  test('an emoji that nobody answered is a reaction, once a person', () {
    final t = thread([
      lookedAt('a'),
      lookedAt('1', text: '👍', author: 'kim'),
      lookedAt('2', text: '👍', author: 'kim'),
      lookedAt('3', text: '👍', author: 'jo'),
      lookedAt('4', text: '🌱', author: 'kim'),
      lookedAt('5', under: 'a', text: '🌱', author: 'kim'),
      // Somebody answered this one, so it's a reply.
      lookedAt('6', text: '👍', author: 'jim'),
      lookedAt('6a', under: '6'),
    ]);
    expect(t.reactions(), [(emoji: '👍', count: 2), (emoji: '🌱', count: 1)]);
    expect(t.reactions('a'), [(emoji: '🌱', count: 1)]);
    expect(lines(t), ['a', '6', '-6a']);
  });

  test('a reply that is not shown is there for what stands under it', () {
    final t = thread([
      lookedAt('a', gone: CommunityNotShown.deleted),
      lookedAt('b', gone: CommunityNotShown.deleted),
      lookedAt('b1', under: 'b'),
      lookedAt('c', gone: CommunityNotShown.blocked),
      lookedAt('d', gone: CommunityNotShown.blocked),
      lookedAt('d1', under: 'd'),
    ]);
    expect(lines(t), ['b', '-b1', 'd', '-d1']);
    // A link can still find it.
    expect(t.find('a')!.notShown, CommunityNotShown.deleted);
  });

  test('a branch may be very deep', () {
    final t = thread([
      for (var i = 0; i < 20000; i++)
        lookedAt('$i', under: i == 0 ? null : '${i - 1}'),
    ]);
    expect(t.rows(), hasLength(20000));
    expect(t.rows().last.depth, 19999);
    expect(t.above('19999'), hasLength(19999));
  });
}
