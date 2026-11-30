package dev.gpui.mobile;

import android.annotation.SuppressLint;
import android.annotation.TargetApi;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.ComponentName;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.graphics.Insets;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.WindowInsets;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;
import android.widget.FrameLayout;
import android.widget.Toast;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import java.io.File;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.Files;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;
import java.util.concurrent.atomic.AtomicBoolean;


import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * NativeActivity host used by GPUI Android applications.
 *
 * <p>The small editor view supplies the InputConnection that NativeActivity
 * itself lacks, enabling full commit/composition callbacks for software IMEs.</p>
 */
public class GpuiActivity extends NativeActivity {
    private static final int EXPORT_EQ_FILE = 1;
    private static final int SHARE_WEBSITE_LINK = 2;
    private static final String EQ_EXPORT_PENDING = "spinorama.eqExportPending";
    private static final String SESSION_STATE = "spinorama.session";
    private static final String STARTUP_TARGET = "spinorama.startup";
    private static final int STARTUP_BROWSE = 1;
    private static final int STARTUP_CEA2034 = 2;
    private GpuiInputView inputView;
    private final AtomicBoolean accessibilityChangeScheduled = new AtomicBoolean();
    private boolean eqExportPending;
    private boolean shareLinkPending;
    private boolean handlesSystemBack;
    private BackCallback backCallback;
    private volatile int startupTarget;

    private static native boolean nativeIsInitialized();
    private static native boolean nativeRestoreSpinoramaSession(String state);
    private static native String nativeSaveSpinoramaSession();
    private static native void nativeOnSpinoramaLink(String url);
    private static native void nativeOnSystemBack();
    private static native void nativeOnSpinoramaInsets(float top, float right, float bottom, float left);
    private static native void nativeCommitText(String text);
    private static native void nativeSetComposingText(String text);
    private static native void nativeFinishComposingText();
    private static native void nativeDeleteSurroundingText(int before, int after);
    private static native String nativeAccessibilitySnapshot();
    private static native boolean nativeAccessibilityAction(long nodeId, int action);

    @Override
    protected void onCreate(Bundle state) {
        ensureNativeLibraryVisibleToJvm();
        Intent launch = getIntent();
        if (state == null && launch != null) {
            if (Intent.ACTION_MAIN.equals(launch.getAction())) {
                startupTarget = STARTUP_BROWSE;
            } else if (Intent.ACTION_VIEW.equals(launch.getAction())
                    && "cea2034".equals(launch.getStringExtra(STARTUP_TARGET))) {
                startupTarget = STARTUP_CEA2034;
            }
        }
        // singleTask delivers subsequent link intents to onNewIntent.
        boolean restored = nativeRestoreSpinoramaSession(
                state == null ? null : state.getString(SESSION_STATE));
        if (!restored) {
            dispatchDeepLink(getIntent());
        }
        super.onCreate(state);
        eqExportPending = state != null && state.getBoolean(EQ_EXPORT_PENDING);
        inputView = new GpuiInputView(this);
        inputView.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_YES);
        FrameLayout.LayoutParams params = new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT);
        params.gravity = Gravity.BOTTOM | Gravity.END;
        addContentView(inputView, params);
        observeInsets();
    }

    /** Returns the target of the original launch, before any new intents. */
    public int gpuiStartupTarget() {
        return startupTarget;
    }

    /** Reports full display after GPUI has drawn the selected startup content. */
    public void gpuiReportStartupFrame(String content) {
        runOnUiThread(() -> {
            boolean matchesLaunch = (startupTarget == STARTUP_BROWSE && content.startsWith("browse-"))
                    || (startupTarget == STARTUP_CEA2034 && content.startsWith("cea2034-"));
            if (matchesLaunch && !isFinishing() && !isDestroyed()) {
                startupTarget = 0;
                reportFullyDrawn();
                Log.i("SpinoramaStartup", "content=" + content);
            }
        });
    }

    /** Enables the host callback while there is a view to close. */
    public void gpuiSetSystemBackEnabled(boolean enabled) {
        runOnUiThread(() -> {
            if (!isDestroyed()) {
                setSystemBackEnabled(enabled);
            }
        });
    }

    private void setSystemBackEnabled(boolean enabled) {
        if (handlesSystemBack == enabled) {
            return;
        }
        handlesSystemBack = enabled;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (enabled) {
                backCallback = new BackCallback(
                        getOnBackInvokedDispatcher(), this::dispatchSystemBack);
            } else {
                backCallback.unregister();
                backCallback = null;
            }
        }
    }

    private void dispatchSystemBack() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsets insets = getWindow().getDecorView().getRootWindowInsets();
            if (insets != null && insets.isVisible(WindowInsets.Type.ime())) {
                gpuiHideKeyboard();
                return;
            }
        }
        nativeOnSystemBack();
    }

    @TargetApi(Build.VERSION_CODES.TIRAMISU)
    private static final class BackCallback {
        private final OnBackInvokedDispatcher dispatcher;
        private final OnBackInvokedCallback callback;

        BackCallback(OnBackInvokedDispatcher dispatcher, OnBackInvokedCallback callback) {
            this.dispatcher = dispatcher;
            this.callback = callback;
            dispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                    callback);
        }

        void unregister() {
            dispatcher.unregisterOnBackInvokedCallback(callback);
        }
    }

    // Android 13 and later use BackCallback. Keep this override for older devices.
    @Override
    @SuppressLint("GestureBackNavigation")
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU && handlesSystemBack) {
            dispatchSystemBack();
        } else {
            super.onBackPressed();
        }
    }

    @Override
    protected void onDestroy() {
        setSystemBackEnabled(false);
        super.onDestroy();
    }

    private void observeInsets() {
        // Android 15 makes the native surface edge-to-edge for this app's target SDK.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            return;
        }
        View decor = getWindow().getDecorView();
        decor.setOnApplyWindowInsetsListener((view, windowInsets) -> {
            Insets bars = windowInsets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            float density = view.getResources().getDisplayMetrics().density;
            nativeOnSpinoramaInsets(bars.top / density, bars.right / density,
                    bars.bottom / density, bars.left / density);
            return view.onApplyWindowInsets(windowInsets);
        });
        decor.requestApplyInsets();
    }

    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putBoolean(EQ_EXPORT_PENDING, eqExportPending);
        state.putString(SESSION_STATE, nativeSaveSpinoramaSession());
    }

    /**
     * Associate NativeActivity's library with this Java class loader.
     *
     * <p>NativeActivity loads {@code android.app.lib_name} through its native
     * glue. That is enough for {@code ANativeActivity_onCreate}, but Android's
     * Java JNI resolver does not associate that dlopen handle with this class
     * loader. Explicitly loading the same library is idempotent and makes the
     * input, accessibility, and deep-link JNI entry points
     * resolvable before Android invokes them.</p>
     */
    private void ensureNativeLibraryVisibleToJvm() {
        try {
            ActivityInfo info = getPackageManager().getActivityInfo(
                    new ComponentName(this, getClass()), PackageManager.GET_META_DATA);
            String library = info.metaData == null
                    ? null
                    : info.metaData.getString("android.app.lib_name");
            if (library == null || library.isEmpty()) {
                throw new IllegalStateException(
                        "android.app.lib_name is required for GPUI NativeActivity hosts");
            }
            System.loadLibrary(library);
        } catch (PackageManager.NameNotFoundException error) {
            throw new IllegalStateException("Unable to resolve the GPUI activity metadata", error);
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        startupTarget = 0;
        setIntent(intent);
        dispatchDeepLink(intent);
    }

    private void dispatchDeepLink(Intent intent) {
        if (intent == null || !Intent.ACTION_VIEW.equals(intent.getAction())) {
            return;
        }
        Uri uri = intent.getData();
        if (uri == null) {
            return;
        }
        nativeOnSpinoramaLink(uri.toString());
    }

    /** Opens the website in a browser even when this app handles its HTTPS links. */
    public void gpuiOpenWebsite(String address) {
        Uri uri = Uri.parse(address);
        String scheme = uri.getScheme();
        if (!"https".equals(scheme) && !"http".equals(scheme)) {
            return;
        }
        runOnUiThread(() -> {
            Intent browser = new Intent(Intent.ACTION_VIEW, uri);
            browser.setSelector(new Intent(Intent.ACTION_MAIN)
                    .addCategory(Intent.CATEGORY_APP_BROWSER));
            try {
                startActivity(browser);
            } catch (ActivityNotFoundException e) {
                android.widget.Toast.makeText(this, "No browser is available.",
                        android.widget.Toast.LENGTH_SHORT).show();
            }
        });
    }

    /** Presents the system Sharesheet with the selected website link. */
    public boolean gpuiShareWebsiteLink(String url) {
        if (isFinishing() || isDestroyed()) {
            return false;
        }
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed() || shareLinkPending) {
                return;
            }
            Intent send = new Intent(Intent.ACTION_SEND)
                    .setType("text/plain")
                    .putExtra(Intent.EXTRA_TEXT, url);
            shareLinkPending = true;
            try {
                startActivityForResult(Intent.createChooser(send, null), SHARE_WEBSITE_LINK);
            } catch (ActivityNotFoundException | SecurityException error) {
                shareLinkPending = false;
                ClipboardManager clipboard = getSystemService(ClipboardManager.class);
                if (clipboard != null) {
                    clipboard.setPrimaryClip(ClipData.newPlainText("Spinorama link", url));
                    Toast.makeText(this, "Link copied", Toast.LENGTH_SHORT).show();
                }
            }
        });
        return true;
    }

    private File stagedEqFile() {
        return new File(getCacheDir(), "spinorama-pending-eq.txt");
    }

    /** Opens the system file picker for one published EQ preset. */
    public void gpuiExportEqFile(String filename, byte[] bytes) {
        runOnUiThread(() -> {
            if (eqExportPending) {
                return;
            }
            try {
                Files.write(stagedEqFile().toPath(), bytes);
                eqExportPending = true;
                Intent picker = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                        .addCategory(Intent.CATEGORY_OPENABLE)
                        .setType("text/plain")
                        .putExtra(Intent.EXTRA_TITLE, filename);
                startActivityForResult(picker, EXPORT_EQ_FILE);
            } catch (ActivityNotFoundException | IOException | SecurityException error) {
                eqExportPending = false;
                stagedEqFile().delete();
                Toast.makeText(this, "Could not open the EQ file picker.", Toast.LENGTH_SHORT)
                        .show();
            }
        });
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == SHARE_WEBSITE_LINK) {
            shareLinkPending = false;
            return;
        }
        if (requestCode != EXPORT_EQ_FILE || !eqExportPending) {
            return;
        }
        eqExportPending = false;
        File staged = stagedEqFile();
        try {
            Uri destination = data == null ? null : data.getData();
            if (resultCode == RESULT_OK && destination != null) {
                byte[] bytes = Files.readAllBytes(staged.toPath());
                new Thread(() -> saveEqFile(destination, bytes), "Spinorama EQ export").start();
            }
        } catch (IOException error) {
            Toast.makeText(this, "Could not read the EQ file to export.", Toast.LENGTH_SHORT)
                    .show();
        } finally {
            staged.delete();
        }
    }

    private void saveEqFile(Uri destination, byte[] bytes) {
        boolean success;
        try (OutputStream output = getContentResolver().openOutputStream(destination)) {
            if (output == null) {
                throw new IOException("File provider did not open the destination");
            }
            output.write(bytes);
            success = true;
        } catch (IOException | SecurityException error) {
            success = false;
        }
        String message = success ? "EQ file saved." : "Could not save the EQ file.";
        runOnUiThread(() -> Toast.makeText(getApplicationContext(), message, Toast.LENGTH_SHORT)
                .show());
    }

    /** Called by Rust; safely moves focus and IME operations to the UI thread. */
    public void gpuiShowKeyboard(int inputType) {
        runOnUiThread(() -> {
            inputView.setInputType(inputType);
            inputView.requestFocus();
            InputMethodManager manager =
                    (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
            if (manager != null) {
                manager.restartInput(inputView);
                manager.showSoftInput(inputView, InputMethodManager.SHOW_IMPLICIT);
            }
        });
    }

    /** Called by Rust; safely hides the software keyboard on the UI thread. */
    public void gpuiHideKeyboard() {
        runOnUiThread(() -> {
            InputMethodManager manager =
                    (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
            if (manager != null) {
                manager.hideSoftInputFromWindow(inputView.getWindowToken(), 0);
            }
            inputView.clearFocus();
        });
    }

    /** Clears IME-owned context when focus moves to a different GPUI input. */
    public void gpuiResetInputShadow() {
        runOnUiThread(() -> {
            if (inputView != null) {
                inputView.resetEditable();
            }
        });
    }

    /** Called by Rust after an AccessKit tree update. */
    public void gpuiAccessibilityChanged() {
        if (!accessibilityChangeScheduled.compareAndSet(false, true)) {
            return;
        }
        runOnUiThread(() -> {
            if (inputView == null) {
                accessibilityChangeScheduled.set(false);
                return;
            }
            inputView.postOnAnimation(() -> {
                accessibilityChangeScheduled.set(false);
                inputView.accessibilityProvider.invalidateSnapshot();
                inputView.sendAccessibilityEvent(
                        AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED);
            });
        });
    }

    /**
     * Ask Android to open a local file with the user's system handler.
     *
     * <p>The GPUI platform thread is not guaranteed to be the Android UI
     * thread, so the entire operation is marshalled through
     * {@link #runOnUiThread(Runnable)}. The provider gives the receiving app a
     * read-only, temporary content URI; a {@code file://} URI is rejected by
     * Android 7 and later.</p>
     */
    public void gpuiOpenWithSystem(String path) {
        if (path == null || path.isEmpty()) {
            return;
        }

        runOnUiThread(() -> {
            File file = new File(path);
            if (!file.isFile()) {
                return;
            }

            try {
                Uri uri = GpuiFileProvider.registerFile(this, file);
                String mimeType = getContentResolver().getType(uri);
                if (mimeType == null) {
                    mimeType = "application/octet-stream";
                }

                Intent intent = new Intent(Intent.ACTION_VIEW)
                        .setDataAndType(uri, mimeType)
                        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                startActivity(intent);
            } catch (ActivityNotFoundException | IOException | SecurityException e) {
                // No compatible handler is a normal user/device condition.
                // Do not include the local path in logs.
                android.util.Log.w("GpuiActivity", "Unable to open file with a system handler", e);
            }
        });
    }

    private static final class GpuiInputView extends View {
        private final Editable editable = new SpannableStringBuilder();
        private final GpuiAccessibilityProvider accessibilityProvider;
        private int inputType = EditorInfo.TYPE_CLASS_TEXT;

        GpuiInputView(Context context) {
            super(context);
            accessibilityProvider = new GpuiAccessibilityProvider(this);
            setFocusable(true);
            setFocusableInTouchMode(true);
        }

        void setInputType(int value) {
            inputType = value;
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return true;
        }

        @Override
        public AccessibilityNodeProvider getAccessibilityNodeProvider() {
            return accessibilityProvider;
        }

        void resetEditable() {
            editable.clear();
            Selection.setSelection(editable, 0);
        }

        private void trimEditable() {
            int excess = InputShadowBufferPolicy.trimPrefixLength(editable.length());
            if (excess > 0) {
                editable.delete(0, excess);
            }
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo attributes) {
            attributes.inputType = inputType;
            attributes.imeOptions = EditorInfo.IME_ACTION_NONE
                    | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
            attributes.initialSelStart = editable.length();
            attributes.initialSelEnd = editable.length();
            return new BaseInputConnection(this, true) {
                @Override
                public Editable getEditable() {
                    return editable;
                }

                @Override
                public boolean commitText(CharSequence text, int newCursorPosition) {
                    nativeCommitText(text == null ? "" : text.toString());
                    boolean committed = super.commitText(text, newCursorPosition);
                    trimEditable();
                    return committed;
                }

                @Override
                public boolean setComposingText(CharSequence text, int newCursorPosition) {
                    nativeSetComposingText(text == null ? "" : text.toString());
                    boolean composing = super.setComposingText(text, newCursorPosition);
                    trimEditable();
                    return composing;
                }

                @Override
                public boolean finishComposingText() {
                    nativeFinishComposingText();
                    return super.finishComposingText();
                }

                @Override
                public boolean deleteSurroundingText(int beforeLength, int afterLength) {
                    nativeDeleteSurroundingText(beforeLength, afterLength);
                    boolean deleted = super.deleteSurroundingText(beforeLength, afterLength);
                    trimEditable();
                    return deleted;
                }
            };
        }
    }

    private static final class GpuiAccessibilityProvider extends AccessibilityNodeProvider {
        private static final int HOST_ID = View.NO_ID;
        private static final int ACTION_CLICK = 1;
        private static final int ACTION_FOCUS = 2;
        private static final int ACTION_INCREMENT = 3;
        private static final int ACTION_DECREMENT = 4;

        private final View host;
        private final Map<Long, Integer> virtualIds = new HashMap<>();
        private final Map<Integer, Long> nodeIds = new HashMap<>();
        private final Map<Long, JSONObject> nodesById = new HashMap<>();
        private final Map<Long, Long> parentIds = new HashMap<>();
        private JSONObject cachedSnapshot;
        private int nextVirtualId = 1;
        private int accessibilityFocusedId = HOST_ID;
        private int pendingListScrollId = HOST_ID;

        GpuiAccessibilityProvider(View host) {
            this.host = host;
        }

        private JSONObject snapshot() throws JSONException {
            if (cachedSnapshot != null) {
                return cachedSnapshot;
            }
            String json = nativeAccessibilitySnapshot();
            JSONObject snapshot = new JSONObject(json == null || json.isEmpty() ? "{}" : json);
            rebuildNodeIndex(snapshot);
            cachedSnapshot = snapshot;
            return snapshot;
        }

        void invalidateSnapshot() {
            cachedSnapshot = null;
            nodesById.clear();
            parentIds.clear();
            int scrolled = pendingListScrollId;
            pendingListScrollId = HOST_ID;
            if (scrolled != HOST_ID) {
                sendScrollEvent(scrolled);
            }
        }

        private void rebuildNodeIndex(JSONObject snapshot) throws JSONException {
            nodesById.clear();
            parentIds.clear();
            JSONArray nodes = snapshot.optJSONArray("nodes");
            if (nodes != null) {
                for (int index = 0; index < nodes.length(); index++) {
                    JSONObject node = nodes.getJSONObject(index);
                    if (node.has("id")) {
                        nodesById.put(
                                GpuiAccessibilityNodeId.fromJsonValue(node.get("id")), node);
                    }
                }
                for (Map.Entry<Long, JSONObject> entry : nodesById.entrySet()) {
                    JSONArray children = entry.getValue().optJSONArray("children");
                    if (children == null) {
                        continue;
                    }
                    for (int index = 0; index < children.length(); index++) {
                        parentIds.put(
                                GpuiAccessibilityNodeId.fromJsonValue(children.get(index)),
                                entry.getKey());
                    }
                }
            }

            Iterator<Map.Entry<Long, Integer>> ids = virtualIds.entrySet().iterator();
            while (ids.hasNext()) {
                Map.Entry<Long, Integer> entry = ids.next();
                if (!nodesById.containsKey(entry.getKey())) {
                    nodeIds.remove(entry.getValue());
                    ids.remove();
                }
            }
        }

        private int virtualId(long nodeId) {
            Integer existing = virtualIds.get(nodeId);
            if (existing != null) {
                return existing;
            }
            if (nextVirtualId <= 0) {
                throw new IllegalStateException("Android accessibility virtual IDs are exhausted");
            }
            // AccessKit IDs are unsigned 64-bit values; Android's virtual
            // view IDs are positive 32-bit integers, so keep an explicit map.
            int id = nextVirtualId++;
            virtualIds.put(nodeId, id);
            nodeIds.put(id, nodeId);
            return id;
        }

        private JSONObject findNode(long nodeId) {
            return nodesById.get(nodeId);
        }

        private Long findParent(long nodeId) {
            return parentIds.get(nodeId);
        }

        private static boolean isScrollList(JSONObject node) {
            return node != null && "List".equals(node.optString("role"))
                    && (node.optBoolean("increment") || node.optBoolean("decrement"));
        }

        private static Rect nodeBounds(JSONObject node) throws JSONException {
            JSONArray bounds = node == null ? null : node.optJSONArray("bounds");
            if (bounds == null || bounds.length() != 4) {
                return new Rect();
            }
            // GPUI gives us physical pixels in the host view's coordinates.
            return new Rect(
                    (int) Math.floor(bounds.getDouble(0)),
                    (int) Math.floor(bounds.getDouble(1)),
                    (int) Math.ceil(bounds.getDouble(2)),
                    (int) Math.ceil(bounds.getDouble(3)));
        }

        private static final class ListContents {
            final Rect bounds = new Rect();
            final int rowCount;
            int firstRow;
            int lastRow = -1;

            ListContents(int rowCount) {
                this.rowCount = rowCount;
                firstRow = rowCount;
            }

            boolean canScroll(Rect viewport, boolean forward) {
                // Virtual lists publish only rows near the viewport. Use their
                // indices to detect additional rows even when the bounds align.
                if (forward) {
                    return bounds.bottom > viewport.bottom
                            || (lastRow >= 0 && lastRow < rowCount - 1);
                }
                return bounds.top < viewport.top || (lastRow >= 0 && firstRow > 0);
            }
        }

        private ListContents listContents(JSONObject list) throws JSONException {
            ListContents content = new ListContents(list.optInt("row_count", 0));
            JSONArray children = list.optJSONArray("children");
            if (children != null) {
                for (int index = 0; index < children.length(); index++) {
                    long child = GpuiAccessibilityNodeId.fromJsonValue(children.get(index));
                    JSONObject row = findNode(child);
                    if (row == null) {
                        continue;
                    }
                    content.bounds.union(nodeBounds(row));
                    int rowIndex = row.optInt("row_index", -1);
                    if (rowIndex >= 0 && rowIndex < content.rowCount) {
                        content.firstRow = Math.min(content.firstRow, rowIndex);
                        content.lastRow = Math.max(content.lastRow, rowIndex);
                    }
                }
            }
            return content;
        }

        private Rect visibleBounds(long nodeId, Rect bounds) throws JSONException {
            Rect visible = new Rect(bounds);
            Rect hostBounds = new Rect();
            if (!host.getLocalVisibleRect(hostBounds) || !visible.intersect(hostBounds)) {
                visible.setEmpty();
                return visible;
            }
            // Rows that scroll outside a list remain in the snapshot with stable IDs.
            // Clip them to the viewport so accessibility focus follows the visible rows.
            for (Long parent = findParent(nodeId); parent != null; parent = findParent(parent)) {
                JSONObject ancestor = findNode(parent);
                if (isScrollList(ancestor) && !visible.intersect(nodeBounds(ancestor))) {
                    visible.setEmpty();
                    break;
                }
            }
            return visible;
        }

        @Override
        public AccessibilityNodeInfo createAccessibilityNodeInfo(int virtualViewId) {
            try {
                JSONObject snapshot = snapshot();
                if (virtualViewId == HOST_ID) {
                    AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(host);
                    host.onInitializeAccessibilityNodeInfo(info);
                    info.setPackageName(host.getContext().getPackageName());
                    info.setClassName(GpuiActivity.class.getName());
                    info.setSource(host);
                    info.setVisibleToUser(true);
                    if (!snapshot.isNull("root")) {
                        JSONObject root = findNode(
                                GpuiAccessibilityNodeId.fromJsonValue(snapshot.get("root")));
                        JSONArray children = root == null ? null : root.optJSONArray("children");
                        if (children != null) {
                            for (int index = 0; index < children.length(); index++) {
                                info.addChild(host, virtualId(
                                        GpuiAccessibilityNodeId.fromJsonValue(children.get(index))));
                            }
                        }
                    }
                    return info;
                }

                Long nodeId = nodeIds.get(virtualViewId);
                if (nodeId == null) {
                    return null;
                }
                JSONObject node = findNode(nodeId);
                if (node == null) {
                    return null;
                }

                AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain();
                info.setPackageName(host.getContext().getPackageName());
                info.setSource(host, virtualViewId);
                Long parent = findParent(nodeId);
                Long rootId = snapshot.isNull("root")
                        ? null
                        : GpuiAccessibilityNodeId.fromJsonValue(snapshot.get("root"));
                if (parent == null || (rootId != null && parent.equals(rootId))) {
                    info.setParent(host);
                } else {
                    info.setParent(host, virtualId(parent));
                }

                String role = node.optString("role", "Unknown");
                info.setClassName(classNameForRole(role));
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && "Heading".equals(role)) {
                    info.setHeading(true);
                }
                String label = node.isNull("label") ? "" : node.optString("label", "");
                String value = node.isNull("value") ? "" : node.optString("value", "");
                String description = node.isNull("description")
                        ? ""
                        : node.optString("description", "");
                info.setContentDescription(label.isEmpty() || description.isEmpty()
                        ? label + description
                        : label + ". " + description);
                if (!value.isEmpty()) {
                    info.setText(value);
                }
                info.setEnabled(!node.optBoolean("disabled", false));
                info.setSelected(node.optBoolean("selected", false));
                Rect bounds = nodeBounds(node);
                Rect visible = visibleBounds(nodeId, bounds);
                info.setVisibleToUser(!visible.isEmpty());
                info.setBoundsInParent(bounds);
                if (!visible.isEmpty()) {
                    int[] location = new int[2];
                    host.getLocationOnScreen(location);
                    visible.offset(location[0], location[1]);
                    info.setBoundsInScreen(visible);
                }

                JSONArray children = node.optJSONArray("children");
                if (children != null) {
                    for (int index = 0; index < children.length(); index++) {
                        info.addChild(host, virtualId(
                                GpuiAccessibilityNodeId.fromJsonValue(children.get(index))));
                    }
                }

                boolean clickable = node.optBoolean("click", false);
                boolean focusable = node.optBoolean("focus", false) || clickable;
                info.setClickable(clickable);
                info.setFocusable(focusable);
                if (clickable) {
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
                }
                if (focusable) {
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_FOCUS);
                }
                info.addAction(
                        virtualViewId == accessibilityFocusedId
                                ? AccessibilityNodeInfo.AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS
                                : AccessibilityNodeInfo.AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS);
                boolean scrollList = isScrollList(node);
                ListContents content = scrollList ? listContents(node) : null;
                boolean scrollForward = node.optBoolean("increment")
                        && (content == null || content.canScroll(bounds, true));
                boolean scrollBackward = node.optBoolean("decrement")
                        && (content == null || content.canScroll(bounds, false));
                if (content != null) {
                    info.setClassName(android.widget.ListView.class.getName());
                    info.setScrollable(scrollForward || scrollBackward);
                    if (content.rowCount > 0) {
                        info.setCollectionInfo(AccessibilityNodeInfo.CollectionInfo.obtain(
                                content.rowCount, 1, false));
                    }
                }
                if (scrollForward) {
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_FORWARD);
                    if (scrollList) {
                        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_DOWN);
                    }
                }
                if (scrollBackward) {
                    info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_BACKWARD);
                    if (scrollList) {
                        info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_UP);
                    }
                }
                info.setAccessibilityFocused(virtualViewId == accessibilityFocusedId);
                return info;
            } catch (JSONException error) {
                return null;
            }
        }

        @Override
        public boolean performAction(int virtualViewId, int action, Bundle arguments) {
            Long nodeId = nodeIds.get(virtualViewId);
            if (nodeId == null) {
                return false;
            }
            if (action == AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS) {
                accessibilityFocusedId = virtualViewId;
                sendVirtualEvent(
                        virtualViewId,
                        AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED);
                return nativeAccessibilityAction(nodeId, ACTION_FOCUS);
            }
            if (action == AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS) {
                accessibilityFocusedId = HOST_ID;
                sendVirtualEvent(
                        virtualViewId,
                        AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED);
                return true;
            }
            if (action == AccessibilityNodeInfo.ACTION_CLICK) {
                return nativeAccessibilityAction(nodeId, ACTION_CLICK);
            }
            if (action == AccessibilityNodeInfo.ACTION_FOCUS) {
                return nativeAccessibilityAction(nodeId, ACTION_FOCUS);
            }
            boolean forward = action == AccessibilityNodeInfo.ACTION_SCROLL_FORWARD
                    || action == AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_DOWN.getId();
            boolean backward = action == AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD
                    || action == AccessibilityNodeInfo.AccessibilityAction.ACTION_SCROLL_UP.getId();
            if (forward || backward) {
                JSONObject node = findNode(nodeId);
                if (node == null || !node.optBoolean(forward ? "increment" : "decrement")) {
                    return false;
                }
                if (isScrollList(node)) {
                    try {
                        if (!listContents(node).canScroll(nodeBounds(node), forward)) {
                            return false;
                        }
                    } catch (JSONException error) {
                        return false;
                    }
                    pendingListScrollId = virtualViewId;
                }
                boolean handled = nativeAccessibilityAction(
                        nodeId, forward ? ACTION_INCREMENT : ACTION_DECREMENT);
                if (!handled && pendingListScrollId == virtualViewId) {
                    pendingListScrollId = HOST_ID;
                }
                return handled;
            }
            return false;
        }

        private void sendScrollEvent(int virtualViewId) {
            try {
                snapshot();
                Long nodeId = nodeIds.get(virtualViewId);
                JSONObject list = nodeId == null ? null : findNode(nodeId);
                if (!isScrollList(list)) {
                    return;
                }
                Rect viewport = nodeBounds(list);
                ListContents content = listContents(list);
                AccessibilityEvent event = AccessibilityEvent.obtain(
                        AccessibilityEvent.TYPE_VIEW_SCROLLED);
                event.setPackageName(host.getContext().getPackageName());
                event.setClassName(android.widget.ListView.class.getName());
                event.setSource(host, virtualViewId);
                event.setScrollable(true);
                if (content.lastRow >= 0) {
                    event.setItemCount(content.rowCount);
                    event.setFromIndex(content.firstRow);
                    event.setToIndex(content.lastRow);
                } else {
                    event.setScrollY(Math.max(0, viewport.top - content.bounds.top));
                    event.setMaxScrollY(Math.max(0, content.bounds.height() - viewport.height()));
                }
                if (host.getParent() != null) {
                    host.getParent().requestSendAccessibilityEvent(host, event);
                }
            } catch (JSONException error) {
                return;
            }
        }

        private void sendVirtualEvent(int virtualViewId, int eventType) {
            AccessibilityEvent event = AccessibilityEvent.obtain(eventType);
            event.setPackageName(host.getContext().getPackageName());
            event.setClassName(GpuiActivity.class.getName());
            event.setSource(host, virtualViewId);
            if (host.getParent() != null) {
                host.getParent().requestSendAccessibilityEvent(host, event);
            }
        }

        private static String classNameForRole(String role) {
            if (role.contains("Button")) {
                return android.widget.Button.class.getName();
            }
            if (role.contains("CheckBox")) {
                return android.widget.CheckBox.class.getName();
            }
            if (role.contains("Switch")) {
                return android.widget.Switch.class.getName();
            }
            if (role.contains("TextInput") || role.contains("SearchInput")) {
                return android.widget.EditText.class.getName();
            }
            if (role.contains("Slider")) {
                return android.widget.SeekBar.class.getName();
            }
            if (role.contains("Image")) {
                return android.widget.ImageView.class.getName();
            }
            return android.widget.TextView.class.getName();
        }
    }
}
