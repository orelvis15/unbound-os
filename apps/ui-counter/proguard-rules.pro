# Métodos del anfitrión que llama el código nativo por JNI.
-keep class com.neomambi.unbound.ui.UnboundHost {
    void requestDrain();
    void measureLeaf(long, int, int, int, int);
    int leafIntrinsic(long, int, int);
}
-keep class com.neomambi.unbound.ui.NativeUi { native <methods>; }
-keep class com.neomambi.unbound.ui.UnboundActivity
