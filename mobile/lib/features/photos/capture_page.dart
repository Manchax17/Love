import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:image_picker/image_picker.dart';
import 'package:material_ui/material_ui.dart';

import '../../app/theme.dart';
import '../../core/date_api.dart';
import '../../core/session.dart';
import 'photos.dart';

class CapturePage extends ConsumerStatefulWidget {
  const CapturePage({super.key, this.avatar = false});
  final bool avatar;

  @override
  ConsumerState<CapturePage> createState() => _CapturePageState();
}

class _CapturePageState extends ConsumerState<CapturePage> {
  final _picker = ImagePicker();
  Uint8List? _preview;
  bool _busy = false;
  String? _error;

  Future<void> _pick(ImageSource source) async {
    if (_busy) return;
    setState(() {
      _error = null;
      _busy = true;
    });
    try {
      final picked = await _picker.pickImage(
        source: source,
        maxWidth: 1920,
        maxHeight: 1920,
        imageQuality: 88,
        requestFullMetadata: false,
      );
      if (picked == null || !mounted) return;
      if (await picked.length() > 8 * 1024 * 1024) {
        if (mounted) setState(() => _error = 'Choose a photo under 8 MB.');
        return;
      }
      final bytes = await picked.readAsBytes();
      if (mounted) setState(() => _preview = bytes);
    } catch (_) {
      if (mounted) {
        setState(
          () =>
              _error = 'Could not open the photo. Check access and try again.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _send() async {
    final bytes = _preview;
    if (_busy || bytes == null) return;
    setState(() {
      _error = null;
      _busy = true;
    });
    try {
      final path = widget.avatar ? '/v1/me/avatar' : '/v1/photos';
      final method = widget.avatar ? 'PUT' : 'POST';
      final kind = bytes.length >= 2 && bytes[0] == 0xff && bytes[1] == 0xd8
          ? 'image/jpeg'
          : 'image/png';
      await ref
          .read(apiProvider)
          .request<dynamic>(
            path,
            method: method,
            contentType: kind,
            data: bytes,
          );
      if (!mounted) return;
      if (widget.avatar) {
        final id = ref.read(sessionProvider).value?['id'];
        ref.invalidate(imageProvider('/v1/users/$id/avatar'));
      } else {
        ref.invalidate(photoPageProvider);
      }
      if (context.canPop()) {
        context.pop();
      } else {
        context.go(widget.avatar ? '/profile' : '/gallery');
      }
    } catch (error) {
      if (mounted) setState(() => _error = safeError(error));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.avatar ? 'Profile photo' : 'Share a photo'),
      ),
      body: SafeArea(
        child: ListView(
          padding: const EdgeInsets.all(AlbumStyle.frame),
          children: [
            Text(
              widget.avatar ? 'Visible to you and your current partner.' : 'Your partner will be able to see this photo. DateAPP removes location and other embedded metadata.',
            ),
            const SizedBox(height: AlbumStyle.gap),
            if (_preview case final bytes?)
              ClipRRect(
                borderRadius: BorderRadius.circular(AlbumStyle.radius),
                child: Image.memory(
                  bytes,
                  height: 260,
                  fit: BoxFit.contain,
                  semanticLabel: 'Selected photo preview',
                ),
              ),
            const SizedBox(height: AlbumStyle.gap),
            OutlinedButton.icon(
              onPressed: _busy ? null : () => _pick(ImageSource.camera),
              icon: const Icon(Icons.photo_camera_outlined),
              label: const Text('Camera'),
            ),
            OutlinedButton.icon(
              onPressed: _busy ? null : () => _pick(ImageSource.gallery),
              icon: const Icon(Icons.photo_library_outlined),
              label: const Text('Choose from gallery'),
            ),
            if (_error case final error?)
              Semantics(
                liveRegion: true,
                child: Text(
                  error,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
            if (_preview != null) ...[
              const SizedBox(height: AlbumStyle.gap),
              FilledButton(
                onPressed: _busy ? null : _send,
                child: Text(
                  _busy
                      ? 'Saving…'
                      : (widget.avatar ? 'Save photo' : 'Send to partner'),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
