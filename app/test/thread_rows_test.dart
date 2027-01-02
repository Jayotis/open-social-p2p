import 'dart:io';
import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/community_notes.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/thread_rows.dart';

import 'community_fixture.dart';

/// What's on the screen, one line each: dashes for how deep, and `…` where
/// more answers go on.
List<String> lines(ThreadRows rows, {Set<String> folded = const {}}) => [
  for (final r in rows.rows(folded: folded))
    '${'-' * r.depth}${r.more ? '…${r.item?.id ?? ''}' : r.item!.id}',
];

CommunityReplyPlace place(int ms, String id) =>
    CommunityReplyPlace(ms: ms, reply: id);

void main() {
  test('each stands under what it answers, and the rest has its place', () {
    final rows = ThreadRows(top: null, newest: false)
      ..take(
        view([
          said('a', ms: 1, answers: 5, left: 2),
          said('b', ms: 2, depth: 1),
          said('c', ms: 3, depth: 1, answers: 4, left: 4),
          said('d', ms: 4, depth: 1),
          said('e', ms: 5),
        ], next: place(5, 'e')),
      );
    expect(lines(rows), ['a', '-b', '-c', '--…c', '-d', '-…a', 'e', '…']);
    expect(lines(rows, folded: {'a'}), ['a', 'e', '…']);
    expect(rows.readTo('a')?.reply, 'd');
    expect(rows.readTo('c'), null, reason: 'none of its answers was read');

    // The rest of what answers a.
    rows.take(
      view([said('f', ms: 6, answers: 1), said('g', ms: 7, depth: 1)]),
      under: 'a',
    );
    expect(lines(rows), [
      'a', '-b', '-c', '--…c', '-d', '-f', '--g', 'e', '…', //
    ]);
    // And the last page of answers to the post.
    rows.take(view([said('h', ms: 8)]));
    expect(lines(rows).last, 'h');
    expect(lines(rows), isNot(contains('…')));
  });

  test('what she writes stands after what she has not read yet', () {
    final rows = ThreadRows(top: null, newest: false)
      ..take(
        view([
          said('a', ms: 1, answers: 3, left: 2),
          said('b', ms: 2, depth: 1),
        ], next: place(1, 'a')),
      )
      ..put(said('mine', ms: 90, own: true), under: 'a')
      ..put(said('mine too', ms: 91, own: true));
    expect(lines(rows), ['a', '-b', '-…a', '-mine', '…', 'mine too']);
    // Reading on fills the gap, and hers isn't there twice.
    rows
      ..take(
        view([
          said('c', ms: 3),
          said('d', ms: 4),
          said('mine', ms: 90, own: true),
        ]),
        under: 'a',
      )
      ..take(view([said('e', ms: 5), said('mine too', ms: 91, own: true)]));
    expect(lines(rows), ['a', '-b', '-c', '-d', '-mine', 'e', 'mine too']);
  });

  test('newest first, hers is the first', () {
    final rows = ThreadRows(top: null, newest: true)
      ..take(view([said('b', ms: 2), said('a', ms: 1)], next: place(1, 'a')))
      ..put(said('mine', ms: 90, own: true));
    expect(lines(rows), ['mine', 'b', 'a', '…']);
  });

  test('one taken away leaves the place for the rest where it was', () {
    final rows = ThreadRows(top: null, newest: false)
      ..take(
        view([
          said('a', ms: 1),
          said('b', ms: 2, answers: 1),
          said('c', ms: 3, depth: 1),
        ], next: place(2, 'b')),
      )
      ..remove('b');
    expect(lines(rows), ['a', '…']);
    expect(rows.readTo(null)?.reply, 'a');
    rows.remove('a');
    expect(lines(rows), ['…']);
    expect(rows.readTo(null), null);
    expect(rows.isEmpty, true);
  });

  test('on a page about one reply, its answers are the first level', () {
    final rows = ThreadRows(top: 'x', newest: false)
      ..take(view([said('a', under: 'x', ms: 1)], next: place(1, 'a')))
      ..put(said('mine', under: 'x', ms: 9, own: true), under: 'x');
    expect(lines(rows), ['a', '…', 'mine']);
  });

  test('read by pages of any size, a thread is as it was written', () {
    for (var seed = 0; seed < 40; seed++) {
      final draw = Random(seed);
      final newest = draw.nextBool();
      // Who answers whom, each later than what it answers.
      final parents = <String, String?>{};
      for (var i = 0; i < 60; i++) {
        final over = draw.nextInt(i + 1);
        parents['r$i'] = over == i || draw.nextInt(3) == 0 ? null : 'r$over';
      }
      int ms(String id) => int.parse(id.substring(1));
      List<String> under(String? id) {
        final ids = [
          for (final MapEntry(:key, :value) in parents.entries)
            if (value == id) key,
        ];
        return newest ? ids.reversed.toList() : ids;
      }

      // As her node answers: some answers, and the first two under each.
      CommunityThreadView page(String? top, CommunityReplyPlace? after) {
        final all = under(top);
        final from = after == null ? 0 : all.indexOf(after.reply) + 1;
        final some = all.skip(from).take(3).toList();
        final out = <CommunityReplyItem>[];
        void add(String id, int depth) {
          final answers = under(id);
          final shown = depth >= 3 ? const <String>[] : answers.take(2);
          out.add(
            said(
              id,
              under: parents[id],
              ms: ms(id),
              depth: depth,
              answers: answers.length,
              left: answers.length - shown.length,
            ),
          );
          for (final a in shown) {
            add(a, depth + 1);
          }
        }

        for (final id in some) {
          add(id, 0);
        }
        final more = from + some.length < all.length;
        return view(out, next: more ? place(ms(some.last), some.last) : null);
      }

      final rows = ThreadRows(top: null, newest: newest)
        ..take(page(null, null));
      // Every place where more goes on is read, in whatever order.
      for (var turn = 0; turn < 500; turn++) {
        final more = rows.rows().where((r) => r.more).toList();
        if (more.isEmpty) break;
        final id = more[draw.nextInt(more.length)].item?.id;
        rows.take(page(id, rows.readTo(id)), under: id);
      }
      final whole = <String>[];
      void walk(String? id, int depth) {
        for (final a in under(id)) {
          whole.add('${'-' * depth}$a');
          walk(a, depth + 1);
        }
      }

      walk(null, 0);
      expect(lines(rows), whole, reason: 'seed $seed');
    }
  });

  group("what the phone keeps of her writing", () {
    late Directory dir;
    late File file;
    setUp(() {
      dir = Directory.systemTemp.createTempSync('community_notes_test');
      file = File('${dir.path}/community-notes.json');
    });
    tearDown(() => dir.deleteSync(recursive: true));

    test('a draft is there after the app was stopped, until it is sent', () {
      CommunityNotes(file)
        ..keep(
          'c',
          'p',
          null,
          const ReplyDraft(text: 'Mine too', to: 'r', name: 'Bob'),
        )
        ..keep('c', 'p', 'r', const ReplyDraft(text: 'Deeper'))
        ..told('c');
      final after = CommunityNotes(file);
      final draft = after.draft('c', 'p', null)!;
      expect((draft.text, draft.to, draft.name), ('Mine too', 'r', 'Bob'));
      expect(after.draft('c', 'p', 'r')!.text, 'Deeper');
      expect(after.draft('c', 'q', null), null);
      expect((after.wasTold('c'), after.wasTold('d')), (true, false));
      after.keep('c', 'p', null, const ReplyDraft(text: '  '));
      expect(CommunityNotes(file).draft('c', 'p', null), null);
      expect(CommunityNotes(file).draft('c', 'p', 'r')!.text, 'Deeper');
    });

    test('the one left longest ago goes first', () {
      final notes = CommunityNotes(file);
      for (var i = 0; i < CommunityNotes.most; i++) {
        notes.keep('c', 'p$i', null, ReplyDraft(text: 'draft $i'));
      }
      // She goes on with the first one, so the second is the oldest.
      notes
        ..keep('c', 'p0', null, const ReplyDraft(text: 'more'))
        ..keep('c', 'new', null, const ReplyDraft(text: 'new'));
      expect(notes.draft('c', 'p0', null)!.text, 'more');
      expect(notes.draft('c', 'p1', null), null);
      expect(notes.draft('c', 'p2', null)!.text, 'draft 2');
    });

    test('a file that is not one of these is none', () {
      file.writeAsStringSync('{"drafts": 3');
      final notes = CommunityNotes(file);
      expect(notes.draft('c', 'p', null), null);
      notes.keep('c', 'p', null, const ReplyDraft(text: 'Still works'));
      expect(CommunityNotes(file).draft('c', 'p', null)!.text, 'Still works');
    });

    test('with the node forgotten, so is all of it', () {
      final notes = CommunityNotes(file)
        ..keep('c', 'p', null, const ReplyDraft(text: 'Mine too'))
        ..told('c')
        ..forget();
      expect(notes.draft('c', 'p', null), null);
      expect(notes.wasTold('c'), false);
      expect(file.existsSync(), false);
    });
  });
}
